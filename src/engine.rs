use crate::adapters;
use crate::config;
use crate::util::*;
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct StepRecord {
    pub role: String,
    pub cli: String,
    pub status: String, // running|passed|failed|dry_run|skipped
    pub exit_code: i64,
    pub verdict: String,
    pub log: String,
    pub started_at: u64,
    pub ended_at: u64,
}

#[derive(Clone, Debug)]
pub struct RunMeta {
    pub id: String,
    pub task: String,
    pub slug: String,
    pub project: String,
    pub status: String, // running|passed|needs_human|failed
    pub assignments: Vec<(String, String)>,
    pub steps: Vec<StepRecord>,
    pub decisions: Vec<String>,
    pub created_at: u64,
    pub updated_at: u64,
}

impl RunMeta {
    pub fn to_json(&self) -> String {
        let assignments: Vec<String> = self.assignments.iter()
            .map(|(r, c)| format!("{{\"role\":{},\"cli\":{}}}", json_str(r), json_str(c)))
            .collect();
        let steps: Vec<String> = self.steps.iter().map(|s| {
            format!("{{\"role\":{},\"cli\":{},\"status\":{},\"exit_code\":{},\"verdict\":{},\"log\":{},\"started_at\":{},\"ended_at\":{}}}",
                json_str(&s.role), json_str(&s.cli), json_str(&s.status), s.exit_code,
                json_str(&s.verdict), json_str(&s.log), s.started_at, s.ended_at)
        }).collect();
        let decisions: Vec<String> = self.decisions.iter().map(|d| json_str(d)).collect();
        format!("{{\"id\":{},\"task\":{},\"slug\":{},\"project\":{},\"status\":{},\"assignments\":[{}],\"steps\":[{}],\"decisions\":[{}],\"created_at\":{},\"updated_at\":{}}}",
            json_str(&self.id), json_str(&self.task), json_str(&self.slug), json_str(&self.project),
            json_str(&self.status), assignments.join(","), steps.join(","), decisions.join(","),
            self.created_at, self.updated_at)
    }
}

#[derive(Clone, Debug)]
pub struct RunOptions {
    pub project: PathBuf,
    pub task: String,
    pub slug: String,
    pub id: Option<String>,
    pub assignments: Vec<(String, String)>, // full role->cli list (6 roles)
    pub model: Option<String>,
    pub auto: bool,
    pub from_step: String,
    pub fix_rounds: usize,
    pub timeout_secs: u64,
    pub dry_run: bool,
    pub skip_summary: bool,
    pub env_file: Option<PathBuf>, // None = disabled
}

pub fn default_assignments() -> Vec<(String, String)> {
    let def = adapters::default_cli();
    ROLES.iter().map(|r| (r.to_string(), def.clone())).collect()
}

pub fn runs_root(project: &Path) -> PathBuf {
    project.join(".orchestra").join("runs")
}

pub fn run_dir(project: &Path, id: &str) -> PathBuf {
    runs_root(project).join(id)
}

fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    // Temp file + rename in the same directory: readers (dashboard API)
    // only ever see the old or the new complete file, never a partial write.
    let tmp = PathBuf::from(format!("{}.tmp{}", path.display(), std::process::id()));
    std::fs::write(&tmp, content)?;
    std::fs::rename(&tmp, path)
}

fn write_meta(project: &Path, meta: &mut RunMeta) {
    meta.updated_at = now_unix();
    let dir = run_dir(project, &meta.id);
    let _ = std::fs::create_dir_all(&dir);
    let _ = write_atomic(&dir.join("meta.json"), &meta.to_json());
}

pub fn new_run_id(project: &Path, slug: &str) -> String {
    let base = format!("{}-{}", slug, now_unix());
    let mut candidate = base.clone();
    let mut n = 2;
    while run_dir(project, &candidate).exists() {
        candidate = format!("{}-{}", base, n);
        n += 1;
    }
    candidate
}

pub fn list_run_ids(project: &Path) -> Vec<String> {
    let root = runs_root(project);
    let mut ids = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&root) {
        for e in entries.flatten() {
            if e.path().join("meta.json").is_file() {
                if let Some(name) = e.file_name().to_str() {
                    ids.push(name.to_string());
                }
            }
        }
    }
    ids.sort();
    ids.reverse();
    ids
}

pub fn load_meta_raw(project: &Path, id: &str) -> Option<String> {
    std::fs::read_to_string(run_dir(project, id).join("meta.json")).ok()
}

/// Human acknowledgement of a finished run (e.g. accepting a gate failure with risks).
/// Operates on our own meta.json text: flips the top-level status (first "status"
/// field, which serializes before any step) and appends to "decisions".
pub fn approve(project: &Path, id: &str, note: &str) -> Result<String, String> {
    let mut raw = load_meta_raw(project, id)
        .ok_or_else(|| format!("run not found: {} (looked in {})", id, runs_root(project).display()))?;
    let decision = format!("human approved {} at {}", id, now_unix());
    let decision = if note.trim().is_empty() { decision } else { format!("{}: {}", decision, note.trim()) };
    if raw.contains("\"decisions\":[]") {
        raw = raw.replacen("\"decisions\":[]", &format!("\"decisions\":[{}]", json_str(&decision)), 1);
    } else if let Some(pos) = raw.find("\"decisions\":[") {
        let insert_at = pos + "\"decisions\":[".len();
        raw.insert_str(insert_at, &format!("{},", json_str(&decision)));
    }
    // top-level status is the first "status":"..." occurrence in our serialization
    if let Some(pos) = raw.find("\"status\":\"") {
        let val_start = pos + "\"status\":\"".len();
        if let Some(end_rel) = raw[val_start..].find('"') {
            raw.replace_range(val_start..val_start + end_rel, "accepted_by_human");
        }
    }
    if let Some(pos) = raw.find("\"updated_at\":") {
        let val_start = pos + "\"updated_at\":".len();
        let end = raw[val_start..].find(|c: char| !c.is_ascii_digit()).map(|i| val_start + i).unwrap_or(raw.len());
        raw.replace_range(val_start..end, &now_unix().to_string());
    }
    write_atomic(&run_dir(project, id).join("meta.json"), &raw).map_err(|e| e.to_string())?;
    Ok(raw)
}

fn child_env(project: &Path, env_file: &Option<PathBuf>) -> (HashMap<String, String>, Vec<String>) {
    let mut extra = HashMap::new();
    let mut applied_names = Vec::new();
    if let Some(rel) = env_file {
        let path = if rel.is_absolute() { rel.clone() } else { project.join(rel) };
        for (k, v) in load_env_file(&path) {
            if std::env::var_os(&k).is_none() {
                applied_names.push(k.clone());
                extra.insert(k, v);
            }
        }
    }
    (extra, applied_names)
}

fn execute_real(cmd: &[String], project: &Path, env: &HashMap<String, String>,
                log_path: &Path, timeout_secs: u64, progress: &dyn Fn(&str)) -> i32 {
    let mut command = Command::new(&cmd[0]);
    command.args(&cmd[1..])
        .current_dir(project)
        .envs(env.iter())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            let msg = format!("failed to spawn {:?}: {}\n", cmd[0], e);
            let _ = std::fs::write(log_path, &msg);
            progress(&msg);
            return 127;
        }
    };
    let (tx, rx) = mpsc::channel::<String>();
    let mut handles = Vec::new();
    if let Some(out) = child.stdout.take() {
        let tx2 = tx.clone();
        handles.push(std::thread::spawn(move || {
            let mut reader = BufReader::new(out);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) => break,
                    Ok(_) => { let _ = tx2.send(line.clone()); }
                    Err(_) => break,
                }
            }
        }));
    }
    if let Some(err) = child.stderr.take() {
        let tx2 = tx.clone();
        handles.push(std::thread::spawn(move || {
            let mut reader = BufReader::new(err);
            let mut buf = [0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let s = String::from_utf8_lossy(&buf[..n]).to_string();
                        if tx2.send(s).is_err() { break; }
                    }
                    Err(_) => break,
                }
            }
        }));
    }
    drop(tx);
    let start = Instant::now();
    let mut log = String::new();
    let mut timed_out = false;
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                log.push_str(&line);
                progress(&line);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if start.elapsed().as_secs() >= timeout_secs {
                    timed_out = true;
                    let _ = child.kill();
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    for h in handles {
        let _ = h.join();
    }
    let _ = std::fs::write(log_path, &log);
    if timed_out {
        return 124;
    }
    child.wait().map(|s| s.code().unwrap_or(1)).unwrap_or(1)
}

fn assignment_for(opts: &RunOptions, role: &str) -> String {
    opts.assignments.iter().find(|(r, _)| r == role)
        .map(|(_, c)| c.clone())
        .unwrap_or_else(|| "fake".to_string())
}

fn handoff_path(project: &Path, slug: &str) -> PathBuf {
    project.join("docs/handoffs").join(format!("{}.md", slug))
}

fn read_handoff(project: &Path, slug: &str) -> String {
    std::fs::read_to_string(handoff_path(project, slug)).unwrap_or_default()
}

fn ensure_skeleton(project: &Path, slug: &str) {
    let _ = std::fs::create_dir_all(project.join("docs/plans"));
    let handoff = handoff_path(project, slug);
    if !handoff.exists() {
        if let Some(parent) = handoff.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&handoff, HANDOFF_TEMPLATE.replace("<task>", slug));
    }
}

fn run_one_step(meta: &mut RunMeta, opts: &RunOptions, role: &str, log_label: &str,
                extra: &str, env: &HashMap<String, String>, endpoints: &[config::Endpoint], progress: &dyn Fn(&str)) -> i32 {
    let cli = assignment_for(opts, role);
    let title = format!("orch:{}:{}", opts.slug, log_label);
    let prompt = adapters::build_prompt(role, &opts.task, &opts.slug, extra);
    let step_no = meta.steps.len() + 1;
    let log_name = format!("{:02}-{}.log", step_no, log_label);
    let mut record = StepRecord {
        role: role.to_string(), cli: cli.clone(), status: "running".to_string(),
        exit_code: -1, verdict: String::new(), log: log_name.clone(),
        started_at: now_unix(), ended_at: 0,
    };

    progress(&format!("\n[orch] === step {} (agent={}, cli={}) ===\n", log_label, adapters::agent_name_for_role(role), cli));

    if opts.dry_run {
        match adapters::build_command_for(&opts.project, &cli, role, &prompt, opts.model.as_deref(), &title, opts.auto) {
            Ok(cmd) => progress(&format!("[orch] $ {}", cmd.join(" "))),
            Err(e) => progress(&format!("[orch] ({}: {})", cli, e)),
        }
        record.status = "dry_run".to_string();
        record.ended_at = now_unix();
        meta.steps.push(record);
        return 0;
    }

    let dir = run_dir(&opts.project, &meta.id);
    let _ = std::fs::create_dir_all(&dir);
    let log_path = dir.join(&log_name);
    let exit_code = if cli == "fake" {
        match adapters::execute_fake(role, &opts.project, &opts.slug, &opts.task) {
            Ok(out) => {
                progress(&out);
                let _ = std::fs::write(&log_path, &out);
                0
            }
            Err(e) => {
                progress(&format!("[fake] error: {}\n", e));
                let _ = std::fs::write(&log_path, format!("error: {}\n", e));
                1
            }
        }
    } else {
        let mut step_env = env.clone();
        step_env.extend(config::child_env_for(&cli, endpoints, env));
        if cli == "codex" {
            if let Some(ep) = endpoints.iter().find(|e| e.cli == "codex") {
                match config::codex_home(&opts.project, ep) {
                    Ok(home) => {
                        progress(&format!("[orch] codex endpoint: generated CODEX_HOME {}\n", home.display()));
                        step_env.insert("CODEX_HOME".to_string(), home.display().to_string());
                    }
                    Err(e) => progress(&format!("[orch] WARNING: codex endpoint home failed: {}\n", e)),
                }
            }
        }
        match adapters::build_command_for(&opts.project, &cli, role, &prompt, opts.model.as_deref(), &title, opts.auto) {
            Ok(cmd) => {
                progress(&format!("[orch] $ {}\n", cmd.join(" ")));
                execute_real(&cmd, &opts.project, &step_env, &log_path, opts.timeout_secs, progress)
            }
            Err(e) => {
                let msg = format!("adapter error: {}\n", e);
                progress(&msg);
                let _ = std::fs::write(&log_path, &msg);
                1
            }
        }
    };

    record.exit_code = exit_code as i64;
    record.status = if exit_code == 0 { "passed".to_string() } else { "failed".to_string() };
    record.ended_at = now_unix();
    if CHECK_ROLES.contains(&role) {
        let text = read_handoff(&opts.project, &opts.slug);
        record.verdict = last_verdict(&text, role).unwrap_or_default();
    }
    meta.steps.push(record);
    write_meta(&opts.project, meta);
    exit_code
}

fn gate_result(project: &Path, slug: &str, role: &str) -> (bool, Option<String>) {
    let text = read_handoff(project, slug);
    let verdict = last_verdict(&text, role);
    (verdict_passed(role, verdict.as_deref()), verdict)
}

/// Run the full pipeline. Returns the final meta (also persisted under
/// <project>/.orchestra/runs/<id>/meta.json, unless dry_run).
pub fn run(opts: &RunOptions, progress: &dyn Fn(&str)) -> RunMeta {
    let id = opts.id.clone().unwrap_or_else(|| new_run_id(&opts.project, &opts.slug));
    let mut meta = RunMeta {
        id: id.clone(), task: opts.task.clone(), slug: opts.slug.clone(),
        project: opts.project.display().to_string(), status: "running".to_string(),
        assignments: opts.assignments.clone(), steps: Vec::new(), decisions: Vec::new(),
        created_at: now_unix(), updated_at: now_unix(),
    };

    let (env, env_names) = child_env(&opts.project, &opts.env_file);
    if !env_names.is_empty() {
        progress(&format!("[orch] env keys applied from {}: {} (values hidden)\n",
                          opts.env_file.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
                          env_names.join(", ")));
    }
    let endpoints = config::load_endpoints(&opts.project);
    for ep in &endpoints {
        let unsup = if ep.cli == "agy" { " [agy: custom endpoints unsupported; stored as note only]" } else { "" };
        progress(&format!("[orch] endpoint {} -> {} (key env: {}, model: {}, kind: {}){}\n",
            ep.cli, ep.base_url, ep.api_key_env, ep.model, ep.kind, unsup));
    }
    if !opts.dry_run {
        ensure_skeleton(&opts.project, &opts.slug);
        write_meta(&opts.project, &mut meta);
    }

    let start_idx = ROLES.iter().position(|r| *r == opts.from_step).unwrap_or(0);
    let idx = |role: &str| ROLES.iter().position(|r| *r == role).unwrap();

    // Planner
    if start_idx <= idx("planner") {
        let code = run_one_step(&mut meta, opts, "planner", "planner", "", &env, &endpoints, progress);
        let plan_exists = opts.project.join("docs/plans").join(format!("{}.md", opts.slug)).exists();
        if !opts.dry_run && (code != 0 || !plan_exists) {
            progress(&format!("[orch] PLAN GATE FAILED (exit={}, plan exists={}). Stopping before dev.\n", code, plan_exists));
            meta.status = "failed".to_string();
            write_meta(&opts.project, &mut meta);
            return meta;
        }
    }
    // Dev
    if start_idx <= idx("dev") {
        let code = run_one_step(&mut meta, opts, "dev", "dev", "", &env, &endpoints, progress);
        if !opts.dry_run && code != 0 {
            progress(&format!("[orch] DEV STEP FAILED (exit={}). Stopping.\n", code));
            meta.status = "failed".to_string();
            write_meta(&opts.project, &mut meta);
            return meta;
        }
    }

    // Checks with fix loop
    let mut gate_failed: Vec<String> = Vec::new();
    if opts.dry_run {
        for role in CHECK_ROLES {
            if start_idx <= idx(role) {
                run_one_step(&mut meta, opts, role, role, "", &env, &endpoints, progress);
            }
        }
    } else {
        for round in 0..=opts.fix_rounds {
            gate_failed.clear();
            for role in CHECK_ROLES {
                if start_idx > idx(role) && round == 0 {
                    // Resumed past this check: trust the handoff verdict if present.
                    let (passed, verdict) = gate_result(&opts.project, &opts.slug, role);
                    progress(&format!("[orch] gate {} (carried): {} verdict={:?}\n", role, if passed { "PASS" } else { "FAIL" }, verdict));
                    if !passed {
                        gate_failed.push(format!("{} (verdict={})", role, verdict.unwrap_or_else(|| "missing".into())));
                    }
                    continue;
                }
                let code = run_one_step(&mut meta, opts, role, role, "", &env, &endpoints, progress);
                let (passed, verdict) = gate_result(&opts.project, &opts.slug, role);
                progress(&format!("[orch] gate {}: {} (verdict={}, exit={})\n", role, if passed { "PASS" } else { "FAIL" }, verdict.as_deref().unwrap_or("none"), code));
                if !passed {
                    gate_failed.push(format!("{} (verdict={})", role, verdict.unwrap_or_else(|| "missing".into())));
                }
            }
            if gate_failed.is_empty() {
                break;
            }
            if round < opts.fix_rounds {
                progress(&format!("[orch] gates failed: {} - fix round {}/{} back to dev\n", gate_failed.join(", "), round + 1, opts.fix_rounds));
                let label = format!("dev-fix{}", round + 1);
                let extra = format!("Previous checks failed: {}. Read the reports in docs/handoffs/{}.md, fix ONLY those findings, re-run relevant tests, update the handoff.", gate_failed.join(", "), opts.slug);
                let code = run_one_step(&mut meta, opts, "dev", &label, &extra, &env, &endpoints, progress);
                if code != 0 {
                    progress("[orch] DEV FIX STEP FAILED. Stopping.\n");
                    meta.status = "failed".to_string();
                    write_meta(&opts.project, &mut meta);
                    return meta;
                }
            }
        }
    }

    if !opts.skip_summary && start_idx <= idx("summary") {
        run_one_step(&mut meta, opts, "summary", "summary", "", &env, &endpoints, progress);
    }

    if !opts.dry_run {
        meta.status = if gate_failed.is_empty() { "passed".to_string() } else { "needs_human".to_string() };
        write_meta(&opts.project, &mut meta);
        progress(&format!("\n[orch] done status={} run={} handoff=docs/handoffs/{}.md\n", meta.status, meta.id, meta.slug));
        progress("[orch] NEXT (human): review verdicts, then push/open PR yourself. This app never pushes/deploys/merges.\n");
    }
    meta
}

pub fn init_project(project: &Path) -> Vec<String> {
    let mut actions = Vec::new();
    let mk = |rel: &str, content: &str, actions: &mut Vec<String>| {
        let path = project.join(rel);
        if path.exists() {
            actions.push(format!("skip (exists): {}", rel));
        } else {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&path, content);
            actions.push(format!("created: {}", rel));
        }
    };
    mk("docs/plans/.gitkeep", "# Plans live here: docs/plans/<task-slug>.md\n", &mut actions);
    mk("docs/handoffs/HANDOFF_TEMPLATE.md", HANDOFF_TEMPLATE, &mut actions);
    mk("AGENTS.md", "# Project agent rules\n\nWorkflow: planner -> dev -> qa -> security -> reviewer -> human approves PR.\nShared memory between tools/agents: docs/plans/<task>.md and docs/handoffs/<task>.md - read them before acting, update the handoff before finishing.\nNo secrets in git. Never push/deploy without human approval.\n", &mut actions);
    // .gitignore: ensure local state ignored (append if present, create if missing gets the lines too)
    let gi = project.join(".gitignore");
    let want = ".orchestra/\n.env.local\n";
    match std::fs::read_to_string(&gi) {
        Ok(existing) => {
            if !existing.contains(".orchestra/") {
                let mut f = OpenOptions::new().append(true).open(&gi).ok();
                if let Some(f) = f.as_mut() {
                    let _ = writeln!(f);
                    let _ = f.write_all(want.as_bytes());
                }
                actions.push("updated: .gitignore (+.orchestra/, +.env.local)".to_string());
            } else {
                actions.push("skip (exists): .gitignore already ignores .orchestra/".to_string());
            }
        }
        Err(_) => {
            let _ = std::fs::write(&gi, want);
            actions.push("created: .gitignore".to_string());
        }
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_pipeline_passes() {
        let dir = std::env::temp_dir().join(format!("orch-eng-{}-{}", std::process::id(), now_unix()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let opts = RunOptions {
            project: dir.clone(), task: "Add login rate limit".into(), slug: "add-login".into(),
            id: None,
            assignments: ROLES.iter().map(|r| (r.to_string(), "fake".to_string())).collect(),
            model: None, auto: false, from_step: "planner".into(), fix_rounds: 1,
            timeout_secs: 60, dry_run: false, skip_summary: false, env_file: None,
        };
        let meta = run(&opts, &|_| {});
        assert_eq!(meta.status, "passed");
        assert!(dir.join("docs/plans/add-login.md").exists());
        let hand = read_handoff(&dir, "add-login");
        assert!(hand.contains("QA: PASS") && hand.contains("SECURITY: PASS") && hand.contains("REVIEW: APPROVE"));
        assert!(load_meta_raw(&dir, &meta.id).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fake_gate_failure_needs_human() {
        let dir = std::env::temp_dir().join(format!("orch-eng-fail-{}-{}", std::process::id(), now_unix()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let opts = RunOptions {
            project: dir.clone(), task: "please fail-qa this".into(), slug: "failcase".into(),
            id: None,
            assignments: ROLES.iter().map(|r| (r.to_string(), "fake".to_string())).collect(),
            model: None, auto: false, from_step: "planner".into(), fix_rounds: 1,
            timeout_secs: 60, dry_run: false, skip_summary: false, env_file: None,
        };
        let meta = run(&opts, &|_| {});
        assert_eq!(meta.status, "needs_human");
        let raw = approve(&dir, &meta.id, "accepted risk for demo").unwrap();
        assert!(raw.contains("accepted_by_human"));
        assert!(raw.contains("accepted risk for demo"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
