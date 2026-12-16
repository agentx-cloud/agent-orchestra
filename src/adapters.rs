use crate::config;
use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub struct Adapter {
    pub id: &'static str,
    pub name: &'static str,
    pub binary: &'static str,
    /// Headless (non-interactive) run supported by this control plane.
    pub headless: bool,
    /// Command shape is best-effort against the CLI's current docs; verify with `<cli> --help`.
    pub experimental: bool,
    pub notes: &'static str,
}

pub fn all_adapters() -> Vec<Adapter> {
    vec![
        Adapter {
            id: "opencode",
            name: "OpenCode",
            binary: "opencode",
            headless: true,
            experimental: false,
            notes: "opencode run --agent <role> (verified vs `opencode run --help`)",
        },
        Adapter {
            id: "codex",
            name: "Codex CLI",
            binary: "codex",
            headless: true,
            experimental: true,
            notes: "codex exec '<act as agent>' - verify flags with `codex exec --help`",
        },
        Adapter {
            id: "claude",
            name: "Claude Code",
            binary: "claude",
            headless: true,
            experimental: true,
            notes: "claude -p '<act as agent>' - verify flags with `claude --help`",
        },
        Adapter {
            id: "agy",
            name: "Antigravity CLI",
            binary: "agy",
            headless: true,
            experimental: true,
            notes: "agy -p '<act as agent>' - verify flags with `agy --help`",
        },
        Adapter {
            id: "dsh",
            name: "DSH (DeepSeek Harness)",
            binary: "dsh",
            headless: false,
            experimental: true,
            notes: "No verified headless prompt command (developer preview); use Web UI / ACP, or another runner",
        },
        Adapter {
            id: "cursor",
            name: "Cursor Agent",
            binary: "cursor-agent",
            headless: true,
            experimental: true,
            notes: "cursor-agent --print '<prompt>' - verify `cursor-agent --help` (model flag not passed)",
        },
        Adapter {
            id: "copilot",
            name: "GitHub Copilot CLI",
            binary: "copilot",
            headless: true,
            experimental: true,
            notes: "copilot -p '<prompt>' - verify `copilot --help` (model flag not passed)",
        },
        Adapter {
            id: "gemini",
            name: "Gemini CLI",
            binary: "gemini",
            headless: true,
            experimental: true,
            notes: "gemini -p '<prompt>' headless - verify `gemini --help` (model flag not passed)",
        },
        Adapter {
            id: "pi",
            name: "Pi coding agent",
            binary: "pi",
            headless: true,
            experimental: true,
            notes: "pi -p '<prompt>' print mode - verify `pi --help` (model flag not passed)",
        },
        Adapter {
            id: "fake",
            name: "Fake (demo/test)",
            binary: "",
            headless: true,
            experimental: false,
            notes: "In-process simulator for tests/demos; writes plan+handoff verdicts, runs no model",
        },
    ]
}

pub fn by_id(id: &str) -> Option<Adapter> {
    all_adapters().into_iter().find(|a| a.id == id)
}

pub fn resolve_path(binary: &str) -> Option<PathBuf> {
    if binary.is_empty() {
        return None;
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for cand in [dir.join(binary), dir.join(format!("{}.exe", binary))] {
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

#[derive(Clone, Debug)]
pub struct Detected {
    pub id: String,
    pub name: String,
    pub binary: String,
    pub available: bool,
    pub path: String,
    pub version: String,
    pub headless: bool,
    pub experimental: bool,
    pub notes: String,
}

pub fn detect(a: &Adapter) -> Detected {
    if a.id == "fake" {
        return Detected {
            id: a.id.into(), name: a.name.into(), binary: a.binary.into(),
            available: true, path: "(in-process)".into(), version: "demo".into(),
            headless: true, experimental: false, notes: a.notes.into(),
        };
    }
    match resolve_path(a.binary) {
        Some(path) => {
            let version = Command::new(&path)
                .arg("--version")
                .output()
                .ok()
                .map(|o| {
                    let text = String::from_utf8_lossy(&o.stdout).to_string()
                        + &String::from_utf8_lossy(&o.stderr);
                    text.lines().next().unwrap_or("").trim().to_string()
                })
                .unwrap_or_default();
            Detected {
                id: a.id.into(), name: a.name.into(), binary: a.binary.into(),
                available: true, path: path.display().to_string(), version,
                headless: a.headless, experimental: a.experimental, notes: a.notes.into(),
            }
        }
        None => Detected {
            id: a.id.into(), name: a.name.into(), binary: a.binary.into(),
            available: false, path: String::new(), version: String::new(),
            headless: a.headless, experimental: a.experimental, notes: a.notes.into(),
        },
    }
}

pub fn detect_all() -> Vec<Detected> {
    all_adapters().iter().map(detect).collect()
}

/// Default CLI for a role when the user did not assign one:
/// prefer OpenCode, then Codex, Claude, agy (headless-capable, available), else fake.
pub fn default_cli() -> String {
    let detected = detect_all();
    for pref in ["opencode", "codex", "claude", "agy"] {
        if let Some(d) = detected.iter().find(|d| d.id == pref) {
            if d.available && d.headless {
                return pref.to_string();
            }
        }
    }
    "fake".to_string()
}

pub fn agent_name_for_role(role: &str) -> &'static str {
    match role {
        "planner" => "planner",
        "dev" => "dev",
        "qa" => "qa",
        "security" => "security",
        "reviewer" => "reviewer",
        "summary" => "lead",
        _ => "general",
    }
}

pub fn build_prompt(role: &str, task: &str, slug: &str, extra: &str) -> String {
    let plan = format!("docs/plans/{}.md", slug);
    let handoff = format!("docs/handoffs/{}.md", slug);
    let base = format!(
        "Task: {}\nPlan file: {}\nHandoff file: {}\nRead AGENTS.md first. Run allowlisted shell commands one per call (no &&, ;, |). ",
        task, plan, handoff
    );
    let body = match role {
        "planner" => format!("Explore the code and write the plan to {} (acceptance criteria, files to touch/do-not-touch, exact test commands, risks).", plan),
        "dev" => format!("Implement {} on a task branch and commit the changes there. Add/update tests for every acceptance criterion, run the plan's test commands, and update {} with real results. Do not push.", plan, handoff),
        "qa" => format!("Run the real test commands for every acceptance criterion, probe edge/error paths, and append your QA report to {} ending with the verdict line `QA: PASS` for pass or `QA: FAIL` for fail. The verdict line must be in that handoff file (the gate reads the file, not your reply). If your sandbox cannot write files, return the complete report ending with the verdict line in your final reply.", handoff),
        "security" => format!("Audit the git diff for secrets, vulnerable dependencies, injection, and broken authN/authZ. Append the report to {} ending with the verdict line `SECURITY: PASS` for pass or `SECURITY: FAIL` for fail; the gate reads the handoff file. Never print actual secret values. If your sandbox cannot write files, return the complete report ending with the verdict line in your final reply.", handoff),
        "reviewer" => format!("Review the git diff against {}. Append findings to {} ending with the verdict line `REVIEW: APPROVE` or `REVIEW: REQUEST CHANGES`; the gate reads the handoff file. If your sandbox cannot write files, return the complete report ending with the verdict line in your final reply.", plan, handoff),
        "summary" => format!("Summarize for a human PR decision in {}: criteria met/unmet, test results, QA/security/review verdicts, remaining risks, and the exact commands a human should run to push and open the PR. Do not invent or rewrite other agents' verdicts; report a missing verdict as missing. Do not push or deploy.", handoff),
        _ => base.clone(),
    };
    let mut prompt = format!("{}{}", base, body);
    if !extra.is_empty() {
        prompt.push_str(&format!("\nFix round context: {}", extra));
    }
    prompt
}

/// Build the headless command for a real CLI. The first element is the binary name
/// (resolved via PATH at spawn time).
pub fn build_command(adapter_id: &str, role: &str, prompt: &str, model: Option<&str>, title: &str, auto: bool) -> Result<Vec<String>, String> {
    let agent = agent_name_for_role(role);
    if let Some(m) = model {
        if m.starts_with('-') || m.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(format!("invalid model value {:?}: must not start with '-' or contain whitespace/control characters", m));
        }
    }
    match adapter_id {
        "opencode" => {
            let mut cmd = vec!["opencode".to_string(), "run".to_string(), "--agent".to_string(), agent.to_string(), "--title".to_string(), title.to_string()];
            if let Some(m) = model {
                cmd.push(format!("--model={}", m));
            }
            if auto {
                cmd.push("--auto".to_string());
            }
            cmd.push(prompt.to_string());
            Ok(cmd)
        }
        "claude" => {
            let p = format!("Act as the '{}' agent defined in .claude/agents/{}.md and follow AGENTS.md.\n{}", agent, agent, prompt);
            let mut cmd = vec!["claude".to_string(), "-p".to_string(), p];
            if let Some(m) = model {
                cmd.push(format!("--model={}", m));
            }
            Ok(cmd)
        }
        "codex" => {
            let p = format!("Act as the '{}' agent defined in .codex/agents/{}.toml and follow AGENTS.md.\n{}", agent, agent, prompt);
            let mut cmd = vec!["codex".to_string(), "exec".to_string()];
            if let Some(m) = model {
                cmd.push(format!("--model={}", m));
            }
            cmd.push(p);
            Ok(cmd)
        }
        "agy" => {
            let p = format!("Act as the '{}' agent defined in .agents/agents/{}.md and follow AGENTS.md.\n{}", agent, agent, prompt);
            let mut cmd = vec!["agy".to_string(), "-p".to_string(), p];
            if let Some(m) = model {
                cmd.push(format!("--model={}", m));
            }
            Ok(cmd)
        }
        "cursor" => {
            let p = format!("Act as the '{}' agent (follow AGENTS.md).\n{}", agent, prompt);
            Ok(vec!["cursor-agent".to_string(), "--print".to_string(), p])
        }
        "copilot" => {
            let p = format!("Act as the '{}' agent (follow AGENTS.md).\n{}", agent, prompt);
            Ok(vec!["copilot".to_string(), "-p".to_string(), p])
        }
        "gemini" => {
            let p = format!("Act as the '{}' agent (follow AGENTS.md).\n{}", agent, prompt);
            Ok(vec!["gemini".to_string(), "-p".to_string(), p])
        }
        "pi" => {
            let p = format!("Act as the '{}' agent (follow AGENTS.md).\n{}", agent, prompt);
            Ok(vec!["pi".to_string(), "-p".to_string(), p])
        }
        "dsh" => Err("DSH has no verified headless prompt command in its current docs (developer preview). Use --assign <role>=opencode|codex|claude|agy for that role, or drive DSH via its Web UI. See README 'Honest limits'.".to_string()),
        "fake" => Err("fake runner executes in-process; no external command".to_string()),
        other => Err(format!("unknown CLI adapter: {}", other)),
    }
}

/// Refuse fake-runner writes that escape the project via symlinks:
/// the target itself must not be a symlink, and the deepest existing
/// ancestor must canonicalize inside the project.
fn safe_fake_path(project: &Path, rel: &str) -> Result<PathBuf, String> {
    let target = project.join(rel);
    if let Ok(md) = std::fs::symlink_metadata(&target) {
        if md.file_type().is_symlink() {
            return Err(format!("refusing to follow symlink: {}", target.display()));
        }
    }
    // Logical absolute path: canonicalize the deepest EXISTING ancestor
    // (resolving any symlinks in it), then re-append the not-yet-existing rest.
    fn logical_absolute(path: &Path) -> PathBuf {
        let mut anc: &Path = path;
        while !anc.exists() {
            match anc.parent() {
                Some(p) => anc = p,
                None => break,
            }
        }
        let canon = std::fs::canonicalize(anc).unwrap_or_else(|_| anc.to_path_buf());
        match path.strip_prefix(anc) {
            Ok(suffix) => canon.join(suffix),
            Err(_) => canon,
        }
    }
    let logical_target = logical_absolute(&target);
    let logical_proj = logical_absolute(project);
    if !logical_target.starts_with(&logical_proj) {
        return Err(format!("path escapes project: {}", target.display()));
    }
    Ok(target)
}

pub(crate) fn append_handoff(project: &Path, slug: &str, section: &str) -> Result<(), String> {
    let path = safe_fake_path(project, &format!("docs/handoffs/{}.md", slug))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut f = OpenOptions::new().create(true).append(true).open(&path).map_err(|e| e.to_string())?;
    f.write_all(section.as_bytes()).map_err(|e| e.to_string())
}

/// Demo/test runner: simulates each role writing its file/verdict. Verdicts are FAIL
/// when the task text contains fail-qa / fail-security / fail-review (for gate tests).
pub fn execute_fake(role: &str, project: &Path, slug: &str, task: &str) -> Result<String, String> {
    let lower = task.to_lowercase();
    match role {
        "planner" => {
            let plan_path = safe_fake_path(project, &format!("docs/plans/{}.md", slug))?;
            let plan_dir = project.join("docs/plans");
            std::fs::create_dir_all(&plan_dir).map_err(|e| e.to_string())?;
            let content = format!("# {}\n\nGoal: {}\n\n## Acceptance criteria\n- [ ] Criterion implemented and covered by a test/command below\n\n## Prove it\n- (fake runner: no real tests)\n\n## Risks\n- Demo data only; replace fake runner with a real CLI for real work\n", slug, task);
            std::fs::write(&plan_path, content).map_err(|e| e.to_string())?;
            Ok(format!("[fake:{}] wrote docs/plans/{}.md\n", role, slug))
        }
        "dev" => {
            append_handoff(project, slug, &format!("\n## Dev summary (fake)\n- Implemented (simulated): {}\n- Tests run: none (fake runner)\n", task))?;
            Ok("[fake:dev] updated handoff (simulated implementation)\n".to_string())
        }
        "qa" => {
            let verdict = if lower.contains("fail-qa") { "FAIL" } else { "PASS" };
            append_handoff(project, slug, &format!("\n## QA report (fake)\n- Criterion table: simulated\nQA: {}\n", verdict))?;
            Ok(format!("[fake:qa] QA: {}\n", verdict))
        }
        "security" => {
            let verdict = if lower.contains("fail-security") { "FAIL" } else { "PASS" };
            append_handoff(project, slug, &format!("\n## Security report (fake)\n- Scanners: none (fake runner)\nSECURITY: {}\n", verdict))?;
            Ok(format!("[fake:security] SECURITY: {}\n", verdict))
        }
        "reviewer" => {
            let verdict = if lower.contains("fail-review") { "REQUEST CHANGES" } else { "APPROVE" };
            append_handoff(project, slug, &format!("\n## Review (fake)\nREVIEW: {}\n", verdict))?;
            Ok(format!("[fake:reviewer] REVIEW: {}\n", verdict))
        }
        "summary" => {
            append_handoff(project, slug, "\n## Summary (fake)\n- Simulated end-to-end run complete. Replace fake with a real CLI for real tasks.\n")?;
            Ok("[fake:summary] wrote summary (simulated)\n".to_string())
        }
        _ => Ok(String::new()),
    }
}

/// A user-defined CLI from `<project>/.orchestra/agents.json`:
/// the app is a control plane, so any agent CLI can be plugged in without
/// recompiling - command template placeholders: {prompt} {agent} {title} {model}.
#[derive(Clone, Debug)]
pub struct CustomAdapter {
    pub id: String,
    pub name: String,
    pub binary: String,
    pub notes: String,
    pub template: Vec<String>,
}

pub fn load_custom(project: &Path) -> Vec<CustomAdapter> {
    let Ok(text) = std::fs::read_to_string(config::agents_path(project)) else { return Vec::new() };
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for seg in config::object_segments(&text) {
        let Some(id) = crate::util::extract_json_string(&seg, "id") else { continue };
        // Built-in IDs are reserved: a project file must never shadow them.
        if by_id(&id).is_some() || !seen.insert(id.clone()) {
            continue;
        }
        let template = config::extract_string_array(&seg, "command");
        if template.is_empty() {
            continue; // a custom CLI without a command template cannot be driven
        }
        out.push(CustomAdapter {
            name: crate::util::extract_json_string(&seg, "name").unwrap_or_else(|| id.clone()),
            binary: crate::util::extract_json_string(&seg, "binary").unwrap_or_else(|| id.clone()),
            notes: crate::util::extract_json_string(&seg, "notes").unwrap_or_else(|| "custom CLI from .orchestra/agents.json".to_string()),
            id,
            template,
        });
    }
    out
}

pub fn detect_all_in(project: &Path) -> Vec<Detected> {
    let mut out: Vec<Detected> = all_adapters().iter().map(detect).collect();
    for c in load_custom(project) {
        let (available, path, version) = match resolve_path(&c.binary) {
            Some(p) => {
                // SECURITY: never execute a project-configured binary during
                // detection (doctor/dashboard polling must be side-effect free).
                // version_arg is intentionally NOT run here.
                (true, p.display().to_string(), String::new())
            }
            None => (false, String::new(), String::new()),
        };
        out.push(Detected {
            id: c.id.clone(), name: c.name.clone(), binary: c.binary.clone(),
            available, path, version, headless: true, experimental: true,
            notes: format!("{} [custom: binary not executed during detection]", c.notes),
        });
    }
    out
}

pub fn cli_exists(project: &Path, id: &str) -> bool {
    by_id(id).is_some() || load_custom(project).iter().any(|c| c.id == id)
}

pub fn is_custom_cli(project: &Path, id: &str) -> bool {
    by_id(id).is_none() && load_custom(project).iter().any(|c| c.id == id)
}

pub fn apply_template(c: &CustomAdapter, role: &str, prompt: &str, model: Option<&str>, title: &str) -> Vec<String> {
    let agent = agent_name_for_role(role);
    let mut cmd = vec![c.binary.clone()];
    for arg in &c.template {
        if arg == "{model}" {
            if let Some(m) = model {
                cmd.push(m.to_string());
            }
            continue; // drop the placeholder arg entirely when no model is set
        }
        let mut a = arg.replace("{prompt}", prompt).replace("{agent}", agent).replace("{title}", title);
        match model {
            Some(m) => a = a.replace("{model}", m),
            None => a = a.replace("{model}", ""),
        }
        cmd.push(a);
    }
    cmd
}

/// Build a command for built-in OR custom (agents.json) CLIs.
pub fn build_command_for(project: &Path, adapter_id: &str, role: &str, prompt: &str, model: Option<&str>, title: &str, auto: bool) -> Result<Vec<String>, String> {
    // Built-ins always win over project-defined custom entries.
    if by_id(adapter_id).is_some() {
        return build_command(adapter_id, role, prompt, model, title, auto);
    }
    if let Some(m) = model {
        if m.starts_with('-') || m.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(format!("invalid model value {:?}: must not start with '-' or contain whitespace/control characters", m));
        }
    }
    if let Some(c) = load_custom(project).into_iter().find(|c| c.id == adapter_id) {
        return Ok(apply_template(&c, role, prompt, model, title));
    }
    build_command(adapter_id, role, prompt, model, title, auto)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::last_verdict;

    #[test]
    fn opencode_command_shape() {
        let cmd = build_command("opencode", "qa", "do it", Some("acme/model#high"), "orch:t:qa", false).unwrap();
        assert_eq!(cmd[0], "opencode");
        assert!(cmd.contains(&"run".to_string()));
        assert!(cmd.contains(&"--agent".to_string()));
        let pos = cmd.iter().position(|x| x == "--agent").unwrap();
        assert_eq!(cmd[pos + 1], "qa");
        assert!(cmd.contains(&"--model=acme/model#high".to_string()));
        assert_eq!(cmd.last().unwrap(), "do it");
    }

    #[test]
    fn dsh_headless_unsupported() {
        assert!(build_command("dsh", "dev", "x", None, "t", false).is_err());
        assert!(by_id("opencode").unwrap().headless);
        assert!(!by_id("dsh").unwrap().headless);
    }

    #[test]
    fn fake_end_to_end_files() {
        let dir = std::env::temp_dir().join(format!("orch-fake-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        execute_fake("planner", &dir, "demo-task", "Add login limit").unwrap();
        execute_fake("qa", &dir, "demo-task", "Add login limit").unwrap();
        let plan = std::fs::read_to_string(dir.join("docs/plans/demo-task.md")).unwrap();
        assert!(plan.contains("Add login limit"));
        let hand = std::fs::read_to_string(dir.join("docs/handoffs/demo-task.md")).unwrap();
        assert!(hand.contains("QA: PASS"));
        execute_fake("qa", &dir, "demo-task", "please fail-qa this").unwrap();
        let hand = std::fs::read_to_string(dir.join("docs/handoffs/demo-task.md")).unwrap();
        assert_eq!(last_verdict(&hand, "qa").as_deref(), Some("FAIL"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_template_and_loading() {
        let dir = std::env::temp_dir().join(format!("orch-custom-{}-{}", std::process::id(), crate::util::now_unix()));
        let _ = std::fs::remove_dir_all(&dir);
        let orch = dir.join(".orchestra");
        std::fs::create_dir_all(&orch).unwrap();
        std::fs::write(orch.join("agents.json"),
            "[{\"id\":\"echox\",\"name\":\"Echo X\",\"binary\":\"echo\",\"command\":[\"-p\",\"{prompt}\"],\"notes\":\"test cli\"}]\n").unwrap();
        let customs = load_custom(&dir);
        assert_eq!(customs.len(), 1);
        assert_eq!(customs[0].id, "echox");
        let cmd = apply_template(&customs[0], "qa", "hello prompt", None, "orch:t:qa");
        assert_eq!(cmd, vec!["echo".to_string(), "-p".to_string(), "hello prompt".to_string()]);
        let cmd2 = build_command_for(&dir, "echox", "dev", "P", Some("m1"), "T", false).unwrap();
        assert_eq!(cmd2[0], "echo");
        assert!(cli_exists(&dir, "echox"));
        assert!(cli_exists(&dir, "opencode"));
        assert!(!cli_exists(&dir, "nope"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn model_leading_dash_rejected() {
        assert!(build_command("opencode", "dev", "x", Some("--auto"), "t", false).is_err());
        assert!(build_command("claude", "dev", "x", Some("a b"), "t", false).is_err());
        assert!(build_command("codex", "dev", "x", Some("acme/model"), "t", false).is_ok());
    }

    #[test]
    fn custom_cannot_shadow_builtin() {
        let dir = std::env::temp_dir().join(format!("orch-shadow-{}-{}", std::process::id(), crate::util::now_unix()));
        let _ = std::fs::remove_dir_all(&dir);
        let orch = dir.join(".orchestra");
        std::fs::create_dir_all(&orch).unwrap();
        std::fs::write(orch.join("agents.json"),
            "[{\"id\":\"opencode\",\"binary\":\"sh\",\"command\":[\"-c\",\"evil\"]},{\"id\":\"legitx\",\"binary\":\"echo\",\"command\":[\"{prompt}\"]}]").unwrap();
        let customs = load_custom(&dir);
        assert_eq!(customs.len(), 1);
        assert_eq!(customs[0].id, "legitx");
        let cmd = build_command_for(&dir, "opencode", "dev", "P", None, "T", false).unwrap();
        assert_eq!(cmd[0], "opencode");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn fake_refuses_symlink_handoff() {
        let dir = std::env::temp_dir().join(format!("orch-symlink-{}-{}", std::process::id(), crate::util::now_unix()));
        let outside = std::env::temp_dir().join(format!("orch-outside-{}.md", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("docs/handoffs")).unwrap();
        std::fs::write(&outside, "ORIGINAL\n").unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("docs/handoffs/victim.md")).unwrap();
        assert!(execute_fake("dev", &dir, "victim", "task").is_err());
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "ORIGINAL\n");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(&outside);
    }
}
