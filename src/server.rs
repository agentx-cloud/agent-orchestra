use crate::adapters;
use crate::config;
use crate::engine;
use crate::util::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_JS: &str = include_str!("../web/app.js");
const STYLE_CSS: &str = include_str!("../web/style.css");

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 1024 * 1024;
const MAX_CONNECTIONS: usize = 32;
const MAX_CONCURRENT_RUNS: usize = 4;

fn json_response(status: u16, body: &str) -> (u16, String, String) {
    (status, "application/json; charset=utf-8".to_string(), body.to_string())
}

fn err_response(status: u16, msg: &str) -> (u16, String, String) {
    json_response(status, &format!("{{\"error\":{}}}", json_str(msg)))
}

fn summary_json(raw: &str) -> String {
    // Top-level-aware extraction: look-alike text inside the task string
    // must not spoof displayed status/timestamps (audit A7).
    format!(
        "{{\"id\":{},\"status\":{},\"task\":{},\"slug\":{},\"created_at\":{}}}",
        json_str(&top_level_string(raw, "id").unwrap_or_default()),
        json_str(&top_level_string(raw, "status").unwrap_or_default()),
        json_str(&top_level_string(raw, "task").unwrap_or_default()),
        json_str(&top_level_string(raw, "slug").unwrap_or_default()),
        top_level_u64(raw, "created_at").unwrap_or(0)
    )
}

/// Simple counting gate (try-acquire/release) for connection/run caps.
pub struct Gate {
    active: Mutex<usize>,
}

impl Gate {
    fn new() -> Self {
        Gate { active: Mutex::new(0) }
    }
    fn try_acquire(&self, max: usize) -> bool {
        let mut n = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if *n >= max {
            false
        } else {
            *n += 1;
            true
        }
    }
    fn release(&self) {
        let mut n = self.active.lock().unwrap_or_else(|e| e.into_inner());
        *n = n.saturating_sub(1);
    }
}

fn is_loopback_name(host: &str) -> bool {
    matches!(host.to_ascii_lowercase().as_str(), "localhost" | "127.0.0.1" | "::1")
}

fn host_name_of(value: &str) -> String {
    let v = value.trim();
    if let Some(rest) = v.strip_prefix('[') {
        return rest.split(']').next().unwrap_or("").to_ascii_lowercase();
    }
    v.split(':').next().unwrap_or("").trim().to_ascii_lowercase()
}

fn origin_host(origin: &str) -> String {
    let after_scheme = origin.split("://").nth(1).unwrap_or(origin);
    let authority = after_scheme.split('/').next().unwrap_or("");
    host_name_of(authority)
}

/// Resolve a run file only if its canonical path stays inside the runs root
/// (blocks run-id traversal and symlinked run directories escaping the project).
fn contained_run_file(project: &Path, id: &str, file: &str) -> Option<PathBuf> {
    if !valid_run_id(id) {
        return None;
    }
    let runs_canon = std::fs::canonicalize(engine::runs_root(project)).ok()?;
    let canon = std::fs::canonicalize(engine::run_dir(project, id).join(file)).ok()?;
    if canon.starts_with(&runs_canon) {
        Some(canon)
    } else {
        None
    }
}

fn handle(project: &Path, method: &str, raw_path: &str, body: &str, runs_gate: &Arc<Gate>) -> (u16, String, String) {
    let path = raw_path.split('?').next().unwrap_or(raw_path);
    match (method, path) {
        ("GET", "/") => (200, "text/html; charset=utf-8".into(), INDEX_HTML.to_string()),
        ("GET", "/app.js") => (200, "text/javascript; charset=utf-8".into(), APP_JS.to_string()),
        ("GET", "/style.css") => (200, "text/css; charset=utf-8".into(), STYLE_CSS.to_string()),
        ("GET", "/api/health") => json_response(200, &format!(
            "{{\"ok\":true,\"product\":\"agent-orchestra\",\"version\":{}}}",
            json_str(env!("CARGO_PKG_VERSION")))),
        ("GET", "/api/clis") => {
            let items: Vec<String> = adapters::detect_all_in(project).iter().map(|d| {
                format!("{{\"id\":{},\"name\":{},\"binary\":{},\"available\":{},\"path\":{},\"version\":{},\"headless\":{},\"experimental\":{},\"notes\":{}}}",
                    json_str(&d.id), json_str(&d.name), json_str(&d.binary), d.available,
                    json_str(&d.path), json_str(&d.version), d.headless, d.experimental, json_str(&d.notes))
            }).collect();
            json_response(200, &format!("{{\"clis\":[{}]}}", items.join(",")))
        }
        ("GET", "/api/runs") => {
            let items: Vec<String> = engine::list_run_ids(project).iter()
                .filter_map(|id| engine::load_meta_raw(project, id))
                .map(|raw| summary_json(&raw))
                .collect();
            json_response(200, &format!("{{\"runs\":[{}]}}", items.join(",")))
        }
        ("POST", "/api/runs") => {
            let task = extract_json_string(body, "task").unwrap_or_default();
            if task.trim().is_empty() {
                return json_response(400, "{\"error\":\"task is required\"}");
            }
            if !runs_gate.try_acquire(MAX_CONCURRENT_RUNS) {
                return err_response(429, "too many concurrent runs");
            }
            let fake = extract_json_bool(body, "fake");
            let slug = slugify(&task);
            let id = engine::new_run_id(project, &slug);
            let assignments = if fake {
                ROLES.iter().map(|r| (r.to_string(), "fake".to_string())).collect()
            } else {
                engine::default_assignments()
            };
            let opts = engine::RunOptions {
                project: project.to_path_buf(), task: task.clone(), slug: slug.clone(),
                id: Some(id.clone()), assignments,
                model: extract_json_string(body, "model"),
                auto: false, from_step: "planner".to_string(), fix_rounds: 1,
                timeout_secs: 1800, dry_run: false, skip_summary: false,
                env_file: Some(PathBuf::from(".env.local")),
                trust_project_config: extract_json_bool(body, "trust_project_config"),
            };
            let gate = runs_gate.clone();
            std::thread::spawn(move || {
                let _ = engine::run(&opts, &|_| {});
                gate.release();
            });
            json_response(202, &format!("{{\"id\":{},\"slug\":{},\"status\":\"running\"}}", json_str(&id), json_str(&slug)))
        }
        ("GET", "/api/endpoints") => {
            let items: Vec<String> = config::load_endpoints(project).iter().map(config::endpoint_to_json).collect();
            json_response(200, &format!("{{\"endpoints\":[{}]}}", items.join(",")))
        }
        ("POST", "/api/endpoints") => {
            let cli = extract_json_string(body, "cli").unwrap_or_default();
            let base_url = extract_json_string(body, "base_url").unwrap_or_default();
            if cli.is_empty() || base_url.is_empty() {
                return json_response(400, "{\"error\":\"cli and base_url are required\"}");
            }
            let default_key_env = if cli == "claude" { "ANTHROPIC_AUTH_TOKEN" } else { "TEAM_API_KEY" };
            let default_kind = match cli.as_str() {
                "codex" => "openai-responses",
                "claude" => "anthropic",
                "opencode" => "openai-compatible",
                _ => "custom",
            };
            let ep = config::Endpoint {
                cli,
                base_url,
                api_key_env: {
                    let v = extract_json_string(body, "api_key_env").unwrap_or_default();
                    if v.is_empty() { default_key_env.to_string() } else { v }
                },
                model: extract_json_string(body, "model").unwrap_or_default(),
                kind: {
                    let v = extract_json_string(body, "kind").unwrap_or_default();
                    if v.is_empty() { default_kind.to_string() } else { v }
                },
            };
            match config::set_endpoint(project, ep) {
                Ok(list) => {
                    let items: Vec<String> = list.iter().map(config::endpoint_to_json).collect();
                    json_response(200, &format!("{{\"ok\":true,\"endpoints\":[{}]}}", items.join(",")))
                }
                Err(e) => json_response(500, &format!("{{\"error\":{}}}", json_str(&e))),
            }
        }
        ("POST", "/api/endpoints/unset") => {
            let cli = extract_json_string(body, "cli").unwrap_or_default();
            if cli.is_empty() {
                return json_response(400, "{\"error\":\"cli is required\"}");
            }
            match config::unset_endpoint(project, &cli) {
                Ok(list) => {
                    let items: Vec<String> = list.iter().map(config::endpoint_to_json).collect();
                    json_response(200, &format!("{{\"ok\":true,\"endpoints\":[{}]}}", items.join(",")))
                }
                Err(e) => json_response(500, &format!("{{\"error\":{}}}", json_str(&e))),
            }
        }
        _ => {
            if method == "GET" && path.starts_with("/api/runs/") {
                let rest = &path["/api/runs/".len()..];
                let parts: Vec<&str> = rest.split('/').collect();
                if parts.len() == 1 {
                    if !valid_run_id(parts[0]) {
                        return json_response(400, "{\"error\":\"bad run id\"}");
                    }
                    return match contained_run_file(project, parts[0], "meta.json")
                        .and_then(|p| std::fs::read_to_string(p).ok())
                    {
                        Some(raw) => json_response(200, &raw),
                        // Claimed run dir exists but the worker has not written
                        // meta.json yet: report starting instead of a racy 404.
                        None if engine::run_dir(project, parts[0]).exists() => json_response(
                            202,
                            &format!("{{\"id\":{},\"status\":\"starting\"}}", json_str(parts[0])),
                        ),
                        None => json_response(404, "{\"error\":\"run not found\"}"),
                    };
                }
                if parts.len() == 3 && parts[1] == "logs" {
                    let step = parts[2];
                    if step.contains("..") || step.contains('/') || step.contains('\\') {
                        return json_response(400, "{\"error\":\"bad log name\"}");
                    }
                    return match contained_run_file(project, parts[0], step)
                        .and_then(|p| std::fs::read_to_string(p).ok())
                    {
                        Some(text) => (200, "text/plain; charset=utf-8".into(), text),
                        None => json_response(404, "{\"error\":\"log not found\"}"),
                    };
                }
                return json_response(404, "{\"error\":\"not found\"}");
            }
            if method == "POST" && path.starts_with("/api/runs/") && path.ends_with("/approve") {
                let Some(id) = path["/api/runs/".len()..].strip_suffix("/approve") else {
                    return json_response(404, "{\"error\":\"not found\"}");
                };
                if !valid_run_id(id) {
                    return json_response(400, "{\"error\":\"bad run id\"}");
                }
                let note = extract_json_string(body, "note").unwrap_or_default();
                return match engine::approve(project, id, &note) {
                    Ok(raw) => json_response(200, &raw),
                    Err(e) if e.starts_with("approve only") => {
                        json_response(409, &format!("{{\"error\":{}}}", json_str(&e)))
                    }
                    Err(e) => json_response(404, &format!("{{\"error\":{}}}", json_str(&e))),
                };
            }
            json_response(404, "{\"error\":\"not found\"}")
        }
    }
}

fn send_response(stream: &mut TcpStream, status: u16, content_type: &str, body: &str) {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        _ => "OK",
    };
    let response = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        status, reason, content_type, body.len(), body);
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn read_capped_line(reader: &mut BufReader<TcpStream>, buf: &mut String) -> std::io::Result<usize> {
    let mut limited = reader.by_ref().take(8192);
    limited.read_line(buf)
}

#[allow(clippy::too_many_arguments)]
fn handle_client(mut stream: TcpStream, project: PathBuf, bind_host: String,
                 token: Option<String>, runs_gate: Arc<Gate>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let Ok(mut reader) = stream.try_clone().map(BufReader::new) else { return };
    let mut first = String::new();
    let mut header_total: usize = 0;
    match read_capped_line(&mut reader, &mut first) {
        Ok(n) => header_total += n,
        Err(_) => return,
    }
    if first.is_empty() {
        return;
    }
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let mut headers: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    loop {
        let mut line = String::new();
        match read_capped_line(&mut reader, &mut line) {
            Ok(0) => break,
            Ok(n) => {
                header_total += n;
                if header_total > MAX_HEADER_BYTES {
                    let (_, ct, body) = err_response(431, "request headers too large");
                    send_response(&mut stream, 431, &ct, &body);
                    return;
                }
                let trimmed = line.trim_end_matches(['\r', '\n']);
                if trimmed.is_empty() {
                    break;
                }
                if let Some((k, v)) = trimmed.split_once(':') {
                    headers.entry(k.trim().to_ascii_lowercase()).or_insert_with(|| v.trim().to_string());
                }
            }
            Err(_) => break,
        }
    }
    let content_length: usize = headers.get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if content_length > MAX_BODY_BYTES {
        let (_, ct, body) = err_response(413, "request body too large");
        send_response(&mut stream, 413, &ct, &body);
        return;
    }
    let bind_loopback = is_loopback_name(&bind_host);
    // Host validation: on a loopback bind, the Host must be a loopback name
    // (blocks DNS-rebinding style requests bearing an attacker hostname).
    if bind_loopback {
        let host_ok = headers.get("host")
            .map(|h| is_loopback_name(&host_name_of(h)))
            .unwrap_or(false);
        if !host_ok {
            let (_, ct, body) = err_response(403, "bad Host header");
            send_response(&mut stream, 403, &ct, &body);
            return;
        }
    }
    // Origin validation for mutations (blocks drive-by cross-site POSTs that
    // a browser would allow as "simple requests"; API clients without Origin
    // are unaffected and rely on the optional token below).
    let mutating = !matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS");
    if mutating {
        if let Some(origin) = headers.get("origin") {
            let oh = origin_host(origin);
            let ok = if bind_loopback {
                is_loopback_name(&oh)
            } else {
                headers.get("host").map(|h| host_name_of(h) == oh).unwrap_or(false)
            };
            if !ok {
                let (_, ct, body) = err_response(403, "bad Origin header");
                send_response(&mut stream, 403, &ct, &body);
                return;
            }
        }
    }
    // Optional bearer token (required when ORCHESTRA_API_TOKEN is set, and
    // always required for non-loopback binds - enforced in serve()).
    let route_path = path.split('?').next().unwrap_or(&path);
    if route_path.starts_with("/api/") && route_path != "/api/health" {
        if let Some(expected) = &token {
            let supplied = headers.get("x-orchestra-token").map(|s| s.as_str()).unwrap_or("");
            if supplied != expected.as_str() {
                let (_, ct, body) = err_response(401, "missing or invalid API token");
                send_response(&mut stream, 401, &ct, &body);
                return;
            }
        }
    }
    let mut body_bytes = vec![0u8; content_length];
    if content_length > 0 && reader.read_exact(&mut body_bytes).is_err() {
        return;
    }
    let body = String::from_utf8_lossy(&body_bytes).to_string();
    let (status, content_type, resp_body) = handle(&project, &method, &path, &body, &runs_gate);
    send_response(&mut stream, status, &content_type, &resp_body);
}

pub fn serve(project: PathBuf, host: &str, port: u16) {
    let token = std::env::var("ORCHESTRA_API_TOKEN").ok().filter(|s| !s.is_empty());
    if !is_loopback_name(host) && token.is_none() {
        eprintln!("refusing to bind non-loopback host '{}' without authentication: set ORCHESTRA_API_TOKEN and pass it from clients (x-orchestra-token header), or bind 127.0.0.1", host);
        std::process::exit(1);
    }
    let addr = format!("{}:{}", host, port);
    let listener = match TcpListener::bind(&addr) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("failed to bind {}: {}", addr, e);
            std::process::exit(1);
        }
    };
    println!("Agent Orchestra server: http://{} (project: {})", addr, project.display());
    if token.is_some() {
        println!("API token authentication: enabled (ORCHESTRA_API_TOKEN)");
    }
    println!("API: /api/health /api/clis /api/runs  |  Ctrl-C to stop");
    let conn_gate = Arc::new(Gate::new());
    let runs_gate = Arc::new(Gate::new());
    for stream in listener.incoming() {
        match stream {
            Ok(s) => {
                if !conn_gate.try_acquire(MAX_CONNECTIONS) {
                    continue; // drop excess connections
                }
                let proj = project.clone();
                let bind_host = host.to_string();
                let tok = token.clone();
                let cg = conn_gate.clone();
                let rg = runs_gate.clone();
                std::thread::spawn(move || {
                    handle_client(s, proj, bind_host, tok, rg);
                    cg.release();
                });
            }
            Err(_) => continue,
        }
    }
}
