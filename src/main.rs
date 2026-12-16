mod adapters;
mod config;
mod engine;
mod server;
mod team;
mod util;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

const HELP: &str = r#"Agent Orchestra - control plane for external agent CLIs
(OpenCode / Claude Code / Codex / Antigravity `agy` / DSH), with a built-in
planner -> dev -> QA -> security -> reviewer pipeline and human gates.

Usage:
  orchestra doctor [--project DIR]
  orchestra init [--project DIR]     (installs the full team scaffold: role agents,
                                     commands, skills, AGENTS.md, opencode.jsonc, adapters)
  orchestra run "<task>" [--project DIR] [--assign ROLE=CLI]... [--fake]
      [--model provider/model#variant] [--from-step planner|dev|qa|security|reviewer|summary]
      [--fix-rounds N] [--timeout SEC] [--skip-summary] [--dry-run]
      [--env-file .env.local|--no-env-file] [--auto] [--trust-project-config]
  orchestra list [--project DIR]
  orchestra show <run-id> [--project DIR]
  orchestra approve <run-id> [--note TEXT] [--project DIR]
  orchestra serve [--project DIR] [--host 127.0.0.1] [--port 8765]
  orchestra endpoint list|show [--project DIR]
  orchestra endpoint set <cli> --base-url URL [--api-key-env VAR] [--model ID] [--kind KIND] [--project DIR]
  orchestra endpoint unset <cli> [--project DIR]

Roles: planner dev qa security reviewer summary
CLIs:  opencode codex claude agy dsh fake   (fake = demo/test simulator, no model calls)

Examples:
  orchestra doctor
  orchestra init --project .
  orchestra run "Add rate limiting to login" --dry-run
  orchestra run "Add rate limiting to login" --assign dev=codex --assign qa=opencode
  orchestra run "Demo pipeline" --fake
  orchestra serve        # dashboard at http://127.0.0.1:8765

This app never pushes, deploys, or merges. It stops at human gates.
"#;

struct Parsed {
    positional: Vec<String>,
    values: HashMap<String, Vec<String>>,
    bools: HashSet<String>,
}

fn parse_args(args: &[String]) -> Parsed {
    const VALUE_FLAGS: &[&str] = &[
        "--project", "--assign", "--model", "--from-step", "--fix-rounds",
        "--timeout", "--host", "--port", "--env-file", "--note", "--slug",
        "--base-url", "--api-key-env", "--kind",
    ];
    let mut parsed = Parsed { positional: Vec::new(), values: HashMap::new(), bools: HashSet::new() };
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if let Some((flag, inline)) = arg.split_once('=') {
            if VALUE_FLAGS.contains(&flag) {
                parsed.values.entry(flag.to_string()).or_default().push(inline.to_string());
                i += 1;
                continue;
            }
        }
        if VALUE_FLAGS.contains(&arg.as_str()) {
            if i + 1 < args.len() {
                parsed.values.entry(arg.clone()).or_default().push(args[i + 1].clone());
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if arg.starts_with("--") {
            parsed.bools.insert(arg.clone());
        } else {
            parsed.positional.push(arg.clone());
        }
        i += 1;
    }
    parsed
}

impl Parsed {
    fn get(&self, flag: &str) -> Option<String> {
        self.values.get(flag).and_then(|v| v.last()).cloned()
    }
    fn has(&self, flag: &str) -> bool {
        self.bools.contains(flag)
    }
}

fn project_path(parsed: &Parsed) -> PathBuf {
    let raw = parsed.get("--project").unwrap_or_else(|| ".".to_string());
    let p = PathBuf::from(&raw);
    if p.is_absolute() {
        p
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(p)
    }
}

fn cmd_doctor(parsed: &Parsed) -> i32 {
    let project = project_path(parsed);
    println!("Agent Orchestra doctor (project: {})", project.display());
    for d in adapters::detect_all_in(&project) {
        let mark = if d.available { "OK " } else { "-- " };
        let exe = if d.id == "fake" { "-".to_string() } else if d.path.is_empty() { format!("({} not found)", d.binary) } else { d.path.clone() };
        println!("{} {:<10} {:<28} {} {}", mark, d.id, d.name, exe, d.version);
        println!("     headless={} experimental={} :: {}", d.headless, d.experimental, d.notes);
    }
    println!("\nDefault assignments (first available preferred CLI per role):");
    for (role, cli) in engine::default_assignments() {
        println!("  {:<10} -> {}", role, cli);
    }
    let endpoints = config::load_endpoints(&project);
    println!("\nEndpoints configured in .orchestra/endpoints.json (secrets stay in env/.env.local):");
    if endpoints.is_empty() {
        println!("  (none) - set one with: orchestra endpoint set <cli> --base-url <url> --api-key-env <VAR>");
    }
    for ep in &endpoints {
        println!("  {:<10} {} (key env: {}, model: {}, kind: {})", ep.cli, ep.base_url, ep.api_key_env, ep.model, ep.kind);
    }
    let role_agents = ["planner", "dev", "qa", "security", "reviewer", "lead", "orchestrator"];
    let present = role_agents.iter().filter(|r| project.join(".opencode/agents").join(format!("{}.md", r)).is_file()).count();
    if present == role_agents.len() {
        println!("\nTeam scaffold: OK ({} OpenCode role agents + Claude/Codex/Antigravity adapters installed)", role_agents.len());
    } else {
        println!(
            "\nTeam scaffold: MISSING/partial ({}/{} OpenCode role agents in {}) - run: orchestra init --project {}",
            present, role_agents.len(), project.join(".opencode/agents").display(), project.display()
        );
    }
    0
}

fn cmd_init(parsed: &Parsed) -> i32 {
    let project = project_path(parsed);
    if let Err(e) = std::fs::create_dir_all(&project) {
        eprintln!("cannot create project dir {}: {}", project.display(), e);
        return 1;
    }
    for action in engine::init_project(&project) {
        println!("{}", action);
    }
    println!("Next: orchestra doctor && orchestra run \"<task>\" --dry-run");
    0
}

fn cmd_run(parsed: &Parsed) -> i32 {
    let task = parsed.positional.join(" ");
    if task.trim().is_empty() {
        eprintln!("error: task is required, e.g. orchestra run \"Add login rate limit\"\n\n{}", HELP);
        return 2;
    }
    let project = project_path(parsed);
    let mut assignments = engine::default_assignments();
    if parsed.has("--fake") {
        assignments = util::ROLES.iter().map(|r| (r.to_string(), "fake".to_string())).collect();
    }
    if let Some(assign_vals) = parsed.values.get("--assign") {
        for item in assign_vals {
            let Some((role, cli)) = item.split_once('=') else {
                eprintln!("error: --assign must be ROLE=CLI, got {}", item);
                return 2;
            };
            if !util::ROLES.contains(&role) {
                eprintln!("error: unknown role {} (expected one of {:?})", role, util::ROLES);
                return 2;
            }
            if !adapters::cli_exists(&project, cli) {
                eprintln!("error: unknown CLI {} (expected opencode|codex|claude|agy|dsh|cursor|copilot|gemini|pi|fake, or a custom id from .orchestra/agents.json)", cli);
                return 2;
            }
            for slot in assignments.iter_mut() {
                if slot.0 == role {
                    slot.1 = cli.to_string();
                }
            }
        }
    }
    let from_step = parsed.get("--from-step").unwrap_or_else(|| "planner".to_string());
    if !util::ROLES.contains(&from_step.as_str()) {
        eprintln!("error: --from-step must be one of {:?}", util::ROLES);
        return 2;
    }
    let env_file = if parsed.has("--no-env-file") {
        None
    } else {
        Some(PathBuf::from(parsed.get("--env-file").unwrap_or_else(|| ".env.local".to_string())))
    };
    let opts = engine::RunOptions {
        project: project.clone(),
        slug: parsed.get("--slug").unwrap_or_else(|| util::slugify(&task)),
        task,
        id: None,
        assignments,
        model: parsed.get("--model"),
        auto: parsed.has("--auto"),
        from_step,
        fix_rounds: parsed.get("--fix-rounds").and_then(|v| v.parse().ok()).unwrap_or(1),
        timeout_secs: parsed.get("--timeout").and_then(|v| v.parse().ok()).unwrap_or(1800),
        dry_run: parsed.has("--dry-run"),
        skip_summary: parsed.has("--skip-summary"),
        env_file,
        trust_project_config: parsed.has("--trust-project-config"),
    };
    println!("run: {} (slug={}, project={})", opts.task, opts.slug, project.display());
    for (role, cli) in &opts.assignments {
        println!("  {:<10} -> {}", role, cli);
    }
    let meta = engine::run(&opts, &|line: &str| print!("{}", line));
    if opts.dry_run {
        println!("\n[dry-run] nothing executed. run id would be: {}", meta.id);
        return 0;
    }
    println!("run id: {} status: {}", meta.id, meta.status);
    match meta.status.as_str() {
        "passed" => 0,
        "needs_human" => 2,
        _ => 1,
    }
}

fn cmd_list(parsed: &Parsed) -> i32 {
    let project = project_path(parsed);
    let ids = engine::list_run_ids(&project);
    if ids.is_empty() {
        println!("no runs yet in {}/.orchestra/runs", project.display());
        return 0;
    }
    for id in ids {
        if let Some(raw) = engine::load_meta_raw(&project, &id) {
            println!("{}  {:<16} {}", id,
                util::extract_json_string(&raw, "status").unwrap_or_default(),
                util::extract_json_string(&raw, "task").unwrap_or_default());
        }
    }
    0
}

fn cmd_show(parsed: &Parsed, id: &str) -> i32 {
    let project = project_path(parsed);
    match engine::load_meta_raw(&project, id) {
        Some(raw) => {
            println!("{}", raw);
            0
        }
        None => {
            eprintln!("run not found: {}", id);
            1
        }
    }
}

fn cmd_approve(parsed: &Parsed, id: &str) -> i32 {
    let project = project_path(parsed);
    let note = parsed.get("--note").unwrap_or_default();
    match engine::approve(&project, id, &note) {
        Ok(raw) => {
            println!("approved: {} status={}", id, util::extract_json_string(&raw, "status").unwrap_or_default());
            0
        }
        Err(e) => {
            eprintln!("error: {}", e);
            1
        }
    }
}

fn cmd_endpoint(parsed: &Parsed) -> i32 {
    let project = project_path(parsed);
    let action = parsed.positional.first().map(|s| s.as_str()).unwrap_or("list");
    match action {
        "list" | "show" => {
            let endpoints = config::load_endpoints(&project);
            if endpoints.is_empty() {
                println!("no endpoints configured (see: orchestra endpoint set <cli> --base-url <url> --api-key-env <VAR>)");
            }
            for ep in &endpoints {
                println!("{}: {} (key env: {}, model: {}, kind: {})", ep.cli, ep.base_url, ep.api_key_env, ep.model, ep.kind);
            }
            0
        }
        "set" => {
            let Some(cli) = parsed.positional.get(1) else {
                eprintln!("usage: orchestra endpoint set <cli> --base-url <url> [--api-key-env VAR] [--model ID] [--kind KIND]");
                return 2;
            };
            let Some(base_url) = parsed.get("--base-url") else {
                eprintln!("error: --base-url is required for endpoint set");
                return 2;
            };
            let default_key_env = if cli == "claude" { "ANTHROPIC_AUTH_TOKEN" } else { "TEAM_API_KEY" };
            let default_kind = match cli.as_str() {
                "codex" => "openai-responses",
                "claude" => "anthropic",
                "opencode" => "openai-compatible",
                _ => "custom",
            };
            let ep = config::Endpoint {
                cli: cli.clone(),
                base_url,
                api_key_env: parsed.get("--api-key-env").unwrap_or_else(|| default_key_env.to_string()),
                model: parsed.get("--model").unwrap_or_default(),
                kind: parsed.get("--kind").unwrap_or_else(|| default_kind.to_string()),
            };
            if !adapters::cli_exists(&project, cli) {
                println!("warning: {} is not a known built-in/custom CLI id - storing endpoint anyway (custom ids work via .orchestra/agents.json)", cli);
            }
            match config::set_endpoint(&project, ep) {
                Ok(_) => {
                    println!("saved endpoint for {} in .orchestra/endpoints.json (no secret stored; key comes from env var at run time)", cli);
                    match cli.as_str() {
                        "claude" => println!("hint: orchestra passes ANTHROPIC_BASE_URL + token (from the api-key-env var / .env.local) to claude children."),
                        "codex" => println!("hint: at run time orchestra generates .orchestra/codex-home/config.toml (model_providers, wire_api=responses) and sets CODEX_HOME for codex children."),
                        "opencode" => println!("hint: reference ${{OPENCODE_TEAM_BASE_URL}} in your opencode.jsonc provider settings.baseURL; orchestra sets it per run."),
                        "agy" => println!("warning: Antigravity has no custom-endpoint setting; this endpoint is stored as a team note only and not applied."),
                        "dsh" => println!("hint: DSH custom endpoints are configured in DSH Settings (Custom model API, protocol anthropic-messages/openai-completions); orchestra stores this as documentation."),
                        _ => println!("hint: orchestra passes TEAM_GATEWAY_BASE_URL + the api-key-env value to custom CLI children."),
                    }
                    0
                }
                Err(e) => {
                    eprintln!("error: {}", e);
                    1
                }
            }
        }
        "unset" => {
            let Some(cli) = parsed.positional.get(1) else {
                eprintln!("usage: orchestra endpoint unset <cli>");
                return 2;
            };
            match config::unset_endpoint(&project, cli) {
                Ok(_) => {
                    println!("removed endpoint for {}", cli);
                    0
                }
                Err(e) => {
                    eprintln!("error: {}", e);
                    1
                }
            }
        }
        other => {
            eprintln!("unknown endpoint action: {} (expected list|set|unset)", other);
            2
        }
    }
}

fn cmd_serve(parsed: &Parsed) -> i32 {
    let project = project_path(parsed);
    let host = parsed.get("--host").unwrap_or_else(|| "127.0.0.1".to_string());
    let port: u16 = parsed.get("--port").and_then(|v| v.parse().ok()).unwrap_or(8765);
    server::serve(project, &host, port);
    0
}

/// Rust's println! panics on EPIPE (e.g. `orchestra doctor | head`).
/// Restore default SIGPIPE handling so the process just dies silently.
#[cfg(unix)]
fn reset_sigpipe() {
    unsafe {
        extern "C" {
            fn signal(signum: i32, handler: usize) -> usize;
        }
        let _ = signal(13, 0); // SIGPIPE, SIG_DFL
    }
}

#[cfg(not(unix))]
fn reset_sigpipe() {}

fn main() {
    reset_sigpipe();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h" || a == "help") {
        println!("{}", HELP);
        std::process::exit(if args.is_empty() { 2 } else { 0 });
    }
    let cmd = args[0].as_str();
    let parsed = parse_args(&args[1..]);
    let code = match cmd {
        "doctor" => cmd_doctor(&parsed),
        "init" => cmd_init(&parsed),
        "run" => cmd_run(&parsed),
        "list" | "runs" => cmd_list(&parsed),
        "show" => {
            if let Some(id) = parsed.positional.first() {
                cmd_show(&parsed, id)
            } else {
                eprintln!("usage: orchestra show <run-id>");
                2
            }
        }
        "approve" => {
            if let Some(id) = parsed.positional.first() {
                cmd_approve(&parsed, id)
            } else {
                eprintln!("usage: orchestra approve <run-id> [--note TEXT]");
                2
            }
        }
        "endpoint" => cmd_endpoint(&parsed),
        "serve" => cmd_serve(&parsed),
        other => {
            eprintln!("unknown command: {}\n\n{}", other, HELP);
            2
        }
    };
    std::process::exit(code);
}
