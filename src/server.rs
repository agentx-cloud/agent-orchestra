use crate::adapters;
use crate::config;
use crate::engine;
use crate::util::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_JS: &str = include_str!("../web/app.js");
const STYLE_CSS: &str = include_str!("../web/style.css");

fn json_response(status: u16, body: &str) -> (u16, String, String) {
    (status, "application/json; charset=utf-8".to_string(), body.to_string())
}

fn summary_json(raw: &str) -> String {
    format!(
        "{{\"id\":{},\"status\":{},\"task\":{},\"slug\":{},\"created_at\":{}}}",
        json_str(&extract_json_string(raw, "id").unwrap_or_default()),
        json_str(&extract_json_string(raw, "status").unwrap_or_default()),
        json_str(&extract_json_string(raw, "task").unwrap_or_default()),
        json_str(&extract_json_string(raw, "slug").unwrap_or_default()),
        extract_json_u64(raw, "created_at")
    )
}

fn handle(project: &Path, method: &str, raw_path: &str, body: &str) -> (u16, String, String) {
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
            };
            std::thread::spawn(move || {
                let _ = engine::run(&opts, &|_| {});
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
                    return match engine::load_meta_raw(project, parts[0]) {
                        Some(raw) => json_response(200, &raw),
                        None => json_response(404, "{\"error\":\"run not found\"}"),
                    };
                }
                if parts.len() == 3 && parts[1] == "logs" {
                    let step = parts[2];
                    // log file names are server-generated; refuse anything path-like
                    if step.contains("..") || step.contains('/') || step.contains('\\') {
                        return json_response(400, "{\"error\":\"bad log name\"}");
                    }
                    let log_path = engine::run_dir(project, parts[0]).join(step);
                    return match std::fs::read_to_string(&log_path) {
                        Ok(text) => (200, "text/plain; charset=utf-8".into(), text),
                        Err(_) => json_response(404, "{\"error\":\"log not found\"}"),
                    };
                }
                return json_response(404, "{\"error\":\"not found\"}");
            }
            if method == "POST" && path.starts_with("/api/runs/") && path.ends_with("/approve") {
                let rest = &path["/api/runs/".len()..];
                let id = rest.trim_end_matches("/approve");
                let note = extract_json_string(body, "note").unwrap_or_default();
                return match engine::approve(project, id, &note) {
                    Ok(raw) => json_response(200, &raw),
                    Err(e) => json_response(404, &format!("{{\"error\":{}}}", json_str(&e))),
                };
            }
            json_response(404, "{\"error\":\"not found\"}")
        }
    }
}

fn handle_client(mut stream: TcpStream, project: PathBuf) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let Ok(mut reader) = stream.try_clone().map(BufReader::new) else { return };
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() {
        return;
    }
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let mut content_length: usize = 0;
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                let lower = line.to_lowercase();
                if let Some(v) = lower.strip_prefix("content-length:") {
                    content_length = v.trim().parse().unwrap_or(0);
                }
                if line == "\r\n" || line == "\n" {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let mut body_bytes = vec![0u8; content_length];
    let _ = reader.read_exact(&mut body_bytes);
    let body = String::from_utf8_lossy(&body_bytes).to_string();
    let (status, content_type, resp_body) = handle(&project, &method, &path, &body);
    let reason = match status {
        200 => "OK", 202 => "Accepted", 400 => "Bad Request", 404 => "Not Found", _ => "OK",
    };
    let response = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        status, reason, content_type, resp_body.len(), resp_body);
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

pub fn serve(project: PathBuf, host: &str, port: u16) {
    let addr = format!("{}:{}", host, port);
    let listener = match TcpListener::bind(&addr) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("failed to bind {}: {}", addr, e);
            std::process::exit(1);
        }
    };
    println!("Agent Orchestra server: http://{} (project: {})", addr, project.display());
    println!("API: /api/health /api/clis /api/runs  |  Ctrl-C to stop");
    for stream in listener.incoming() {
        match stream {
            Ok(s) => {
                let proj = project.clone();
                std::thread::spawn(move || handle_client(s, proj));
            }
            Err(_) => continue,
        }
    }
}
