use crate::util::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Endpoint {
    pub cli: String,
    pub base_url: String,
    pub api_key_env: String,
    pub model: String,
    pub kind: String,
}

pub fn endpoints_path(project: &Path) -> PathBuf {
    project.join(".orchestra/endpoints.json")
}

pub fn agents_path(project: &Path) -> PathBuf {
    project.join(".orchestra/agents.json")
}

/// Split a JSON document written in our simple style into top-level `{...}` segments.
pub fn object_segments(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut esc = false;
    let mut start = 0usize;
    for (i, ch) in text.char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' => {
                if depth == 0 {
                    start = i;
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    out.push(text[start..=i].to_string());
                }
            }
            _ => {}
        }
    }
    out
}

/// Parse a JSON array of quoted strings following `"key":[...]`.
pub fn extract_string_array(text: &str, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(key_pos) = text.find(&format!("\"{}\"", key)) else { return out };
    let Some(arr_rel) = text[key_pos..].find('[') else { return out };
    let slice = &text[key_pos + arr_rel + 1..];
    let end = slice.find(']').unwrap_or(slice.len());
    let inner = &slice[..end];
    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '"' {
            continue;
        }
        let mut s = String::new();
        let mut closed = false;
        while let Some(c) = chars.next() {
            match c {
                '"' => {
                    closed = true;
                    break;
                }
                '\\' => match chars.next() {
                    Some('n') => s.push('\n'),
                    Some('t') => s.push('\t'),
                    Some('r') => s.push('\r'),
                    Some(other) => s.push(other),
                    None => break,
                },
                c => s.push(c),
            }
        }
        if closed {
            out.push(s);
        }
    }
    out
}

pub fn load_endpoints(project: &Path) -> Vec<Endpoint> {
    let Ok(text) = std::fs::read_to_string(endpoints_path(project)) else { return Vec::new() };
    let mut out = Vec::new();
    for seg in object_segments(&text) {
        let Some(cli) = extract_json_string(&seg, "cli") else { continue };
        out.push(Endpoint {
            cli,
            base_url: extract_json_string(&seg, "base_url").unwrap_or_default(),
            api_key_env: extract_json_string(&seg, "api_key_env").unwrap_or_default(),
            model: extract_json_string(&seg, "model").unwrap_or_default(),
            kind: extract_json_string(&seg, "kind").unwrap_or_default(),
        });
    }
    out
}

pub fn save_endpoints(project: &Path, list: &[Endpoint]) -> Result<(), String> {
    let items: Vec<String> = list.iter().map(|e| {
        format!("{{\"cli\":{},\"base_url\":{},\"api_key_env\":{},\"model\":{},\"kind\":{}}}",
            json_str(&e.cli), json_str(&e.base_url), json_str(&e.api_key_env), json_str(&e.model), json_str(&e.kind))
    }).collect();
    let path = endpoints_path(project);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, format!("[{}]\n", items.join(",\n"))).map_err(|e| e.to_string())
}

pub fn set_endpoint(project: &Path, ep: Endpoint) -> Result<Vec<Endpoint>, String> {
    let mut list = load_endpoints(project);
    if let Some(existing) = list.iter_mut().find(|e| e.cli == ep.cli) {
        *existing = ep;
    } else {
        list.push(ep);
    }
    save_endpoints(project, &list)?;
    Ok(list)
}

pub fn unset_endpoint(project: &Path, cli: &str) -> Result<Vec<Endpoint>, String> {
    let mut list = load_endpoints(project);
    list.retain(|e| e.cli != cli);
    save_endpoints(project, &list)?;
    Ok(list)
}

pub fn endpoint_to_json(e: &Endpoint) -> String {
    format!("{{\"cli\":{},\"base_url\":{},\"api_key_env\":{},\"model\":{},\"kind\":{}}}",
        json_str(&e.cli), json_str(&e.base_url), json_str(&e.api_key_env), json_str(&e.model), json_str(&e.kind))
}

/// Env vars to add for a child CLI process from its endpoint config.
/// `secrets` is the already-merged shell + .env.local environment (name -> value).
/// Secret values are only forwarded into the child's env map, never persisted/logged here.
pub fn child_env_for(cli: &str, endpoints: &[Endpoint], secrets: &HashMap<String, String>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(ep) = endpoints.iter().find(|e| e.cli == cli) else { return out };
    let key_var = if ep.api_key_env.is_empty() { "TEAM_API_KEY".to_string() } else { ep.api_key_env.clone() };
    let key_val = secrets.get(&key_var).cloned()
        .or_else(|| secrets.get("TEAM_API_KEY").cloned())
        .or_else(|| secrets.get("ANTHROPIC_AUTH_TOKEN").cloned());
    match cli {
        "claude" => {
            if !ep.base_url.is_empty() {
                out.insert("ANTHROPIC_BASE_URL".to_string(), ep.base_url.clone());
            }
            if let Some(val) = key_val {
                if key_var == "ANTHROPIC_API_KEY" {
                    out.insert("ANTHROPIC_API_KEY".to_string(), val);
                } else {
                    out.insert("ANTHROPIC_AUTH_TOKEN".to_string(), val);
                }
            }
        }
        "opencode" => {
            // Project opencode.jsonc should reference ${OPENCODE_TEAM_BASE_URL}
            // (or ${TEAM_GATEWAY_BASE_URL}) in providers.*.settings.baseURL.
            if !ep.base_url.is_empty() {
                out.insert("OPENCODE_TEAM_BASE_URL".to_string(), ep.base_url.clone());
                out.insert("TEAM_GATEWAY_BASE_URL".to_string(), ep.base_url.clone());
            }
            if let Some(val) = key_val {
                out.insert("TEAM_API_KEY".to_string(), val);
            }
        }
        "dsh" => {
            if !ep.base_url.is_empty() {
                out.insert("DSH_TEAM_BASE_URL".to_string(), ep.base_url.clone());
            }
        }
        "agy" => {
            // Antigravity has no custom-endpoint setting; endpoint is stored as a
            // note for the team but intentionally not applied.
        }
        _ => {
            // codex (handled via generated CODEX_HOME) and custom CLIs
            if !ep.base_url.is_empty() {
                out.insert("TEAM_GATEWAY_BASE_URL".to_string(), ep.base_url.clone());
                out.insert("OPENCODE_TEAM_BASE_URL".to_string(), ep.base_url.clone());
            }
            if let Some(val) = key_val {
                out.entry(key_var).or_insert(val);
            }
        }
    }
    out
}

/// Generate a CODEX_HOME for a Codex endpoint (user-level ~/.codex/config.toml
/// equivalent), because Codex reads model_providers only from its config home.
/// SECURITY: the user's ~/.codex/auth.json is deliberately NOT copied into the
/// project tree - custom-provider `env_key` auth needs no login, and copying
/// long-lived credentials into a shareable workspace is an unnecessary leak
/// path (audit A3/CI-4). If a built-in-provider login is ever needed, Codex
/// should run with the operator's real CODEX_HOME instead.
pub fn codex_home(project: &Path, ep: &Endpoint) -> Result<PathBuf, String> {
    let home = project.join(".orchestra/codex-home");
    std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    // Refuse to write through a planted symlink escaping the project.
    let canon_home = std::fs::canonicalize(&home).map_err(|e| e.to_string())?;
    let canon_proj = std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
    if !canon_home.starts_with(&canon_proj) {
        return Err(format!("refusing to write codex-home outside project: {}", home.display()));
    }
    let env_key = if ep.api_key_env.is_empty() { "TEAM_API_KEY" } else { ep.api_key_env.as_str() };
    let mut cfg = String::new();
    if !ep.model.is_empty() {
        cfg.push_str(&format!("model = {}\n", json_str(&ep.model)));
    }
    cfg.push_str("model_provider = \"team-gateway\"\n\n");
    cfg.push_str("[model_providers.team-gateway]\n");
    cfg.push_str(&format!("name = {}\n", json_str(&format!("Team Gateway via Agent Orchestra ({})", ep.cli))));
    cfg.push_str(&format!("base_url = {}\n", json_str(&ep.base_url)));
    cfg.push_str(&format!("env_key = {}\n", json_str(env_key)));
    cfg.push_str("wire_api = \"responses\"\n");
    std::fs::write(home.join("config.toml"), cfg).map_err(|e| e.to_string())?;
    Ok(home)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_project(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("orch-cfg-{}-{}-{}", tag, std::process::id(), now_unix()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn endpoint_set_list_unset_no_secret_persisted() {
        let dir = tmp_project("set");
        let ep = Endpoint {
            cli: "codex".into(), base_url: "https://gateway.example.com/v1".into(),
            api_key_env: "TEAM_API_KEY".into(), model: "my-model".into(), kind: "openai-responses".into(),
        };
        set_endpoint(&dir, ep).unwrap();
        let list = load_endpoints(&dir);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].base_url, "https://gateway.example.com/v1");
        let raw = std::fs::read_to_string(endpoints_path(&dir)).unwrap();
        assert!(raw.contains("TEAM_API_KEY")); // env var NAME only
        assert!(!raw.contains("sk-"));
        unset_endpoint(&dir, "codex").unwrap();
        assert!(load_endpoints(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claude_child_env_uses_names_not_stored_secret() {
        let eps = vec![Endpoint {
            cli: "claude".into(), base_url: "https://proxy.example.com/anthropic".into(),
            api_key_env: "MY_TOKEN".into(), model: String::new(), kind: "anthropic".into(),
        }];
        let mut secrets = HashMap::new();
        secrets.insert("MY_TOKEN".to_string(), "secret-value-xyz".to_string());
        let env = child_env_for("claude", &eps, &secrets);
        assert_eq!(env.get("ANTHROPIC_BASE_URL").map(|s| s.as_str()), Some("https://proxy.example.com/anthropic"));
        assert_eq!(env.get("ANTHROPIC_AUTH_TOKEN").map(|s| s.as_str()), Some("secret-value-xyz"));
    }

    #[test]
    fn codex_home_generated() {
        let dir = tmp_project("codex");
        let ep = Endpoint {
            cli: "codex".into(), base_url: "https://gateway.example.com/v1".into(),
            api_key_env: "TEAM_API_KEY".into(), model: "gw/coder".into(), kind: "openai-responses".into(),
        };
        let home = codex_home(&dir, &ep).unwrap();
        let cfg = std::fs::read_to_string(home.join("config.toml")).unwrap();
        assert!(cfg.contains("model_provider = \"team-gateway\""));
        assert!(cfg.contains("base_url = \"https://gateway.example.com/v1\""));
        assert!(cfg.contains("env_key = \"TEAM_API_KEY\""));
        assert!(cfg.contains("wire_api = \"responses\""));
        assert!(cfg.contains("model = \"gw/coder\""));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
