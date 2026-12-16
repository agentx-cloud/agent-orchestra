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
    /// Apply project-delivered .orchestra/endpoints.json + execute custom
    /// CLIs from .orchestra/agents.json. Default false: project config files
    /// from a cloned repo are untrusted until the operator opts in.
    pub trust_project_config: bool,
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

static TMP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    // Temp file + rename in the same directory: readers (dashboard API)
    // only ever see the old or the new complete file, never a partial write.
    // Unique temp name per write (pid + atomic counter) so concurrent
    // writers in this process cannot collide.
    let n = TMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let tmp = PathBuf::from(format!("{}.tmp{}-{}", path.display(), std::process::id(), n));
    std::fs::write(&tmp, content)?;
    std::fs::rename(&tmp, path)
}

fn write_meta(project: &Path, meta: &mut RunMeta) {
    meta.updated_at = now_unix();
    let dir = run_dir(project, &meta.id);
    let _ = std::fs::create_dir_all(&dir);
    let _ = write_atomic(&dir.join("meta.json"), &meta.to_json());
}

/// Claim a run ID by atomically creating its directory, so concurrent
/// submitters in the same second can never receive the same ID.
pub fn new_run_id(project: &Path, slug: &str) -> String {
    let base = format!("{}-{}", slug, now_unix());
    let mut candidate = base.clone();
    let mut n = 2;
    let _ = std::fs::create_dir_all(runs_root(project));
    loop {
        match std::fs::create_dir(run_dir(project, &candidate)) {
            Ok(_) => return candidate,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                candidate = format!("{}-{}", base, n);
                n += 1;
            }
            Err(_) => return candidate, // fallback: write_meta will create it later
        }
    }
}

/// Non-claiming variant for dry-runs: computes the next free ID without
/// creating any directory (dry-run must write nothing).
pub fn peek_run_id(project: &Path, slug: &str) -> String {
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
    if !valid_run_id(id) {
        return None;
    }
    std::fs::read_to_string(run_dir(project, id).join("meta.json")).ok()
}

/// Human acknowledgement of a gate-failed run. Only `needs_human` runs can be
/// approved, and all edits use top-level-field-aware JSON handling (util.rs)
/// so look-alike text inside the task string cannot spoof fields.
pub fn approve(project: &Path, id: &str, note: &str) -> Result<String, String> {
    if !valid_run_id(id) {
        return Err(format!("invalid run id: {:?}", id));
    }
    let raw0 = load_meta_raw(project, id)
        .ok_or_else(|| format!("run not found: {} (looked in {})", id, runs_root(project).display()))?;
    let status = top_level_string(&raw0, "status").unwrap_or_default();
    if status != "needs_human" {
        return Err(format!("approve only allowed for needs_human runs (current status: {})", status));
    }
    let decision = format!("human approved {} at {}", id, now_unix());
    let decision = if note.trim().is_empty() { decision } else { format!("{}: {}", decision, note.trim()) };
    let raw = insert_top_level_array_string(&raw0, "decisions", &decision)
        .ok_or_else(|| "decisions field not found in meta.json".to_string())?;
    let raw = replace_top_level_string(&raw, "status", "accepted_by_human")
        .ok_or_else(|| "status field not found in meta.json".to_string())?;
    let raw = replace_top_level_u64(&raw, "updated_at", now_unix()).unwrap_or(raw);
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

#[cfg(unix)]
fn spawn_in_new_session(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    unsafe {
        command.pre_exec(|| {
            extern "C" {
                fn setsid() -> i32;
            }
            if setsid() == -1 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
}

#[cfg(not(unix))]
fn spawn_in_new_session(_command: &mut Command) {}

#[cfg(unix)]
fn kill_process_group(pid: u32, sig: i32) {
    unsafe {
        extern "C" {
            fn killpg(pgid: i32, sig: i32) -> i32;
        }
        let _ = killpg(pid as i32, sig);
    }
}

#[cfg(not(unix))]
fn kill_process_group(_pid: u32, _sig: i32) {}

const OUTPUT_CAP: usize = 10 * 1024 * 1024;

fn append_capped(log: &mut String, truncated: &mut bool, line: &str, progress: &dyn Fn(&str)) {
    if *truncated {
        return;
    }
    if log.len() + line.len() > OUTPUT_CAP {
        let mut keep = OUTPUT_CAP.saturating_sub(log.len());
        while keep > 0 && line.get(..keep).is_none() {
            keep -= 1;
        }
        if let Some(part) = line.get(..keep) {
            log.push_str(part);
        }
        log.push_str("\n[output truncated at 10MB]\n");
        *truncated = true;
        progress("[orch] output truncated at 10MB\n");
    } else {
        log.push_str(line);
        progress(line);
    }
}

fn execute_real(cmd: &[String], project: &Path, env: &HashMap<String, String>,
                log_path: &Path, timeout_secs: u64, progress: &dyn Fn(&str)) -> i32 {
    let mut command = Command::new(&cmd[0]);
    command.args(&cmd[1..])
        .current_dir(project)
        .envs(env.iter())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    spawn_in_new_session(&mut command);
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
    let child_pid = child.id();
    let start = Instant::now();
    let mut log = String::new();
    let mut truncated = false;
    let mut timed_out = false;
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => append_capped(&mut log, &mut truncated, &line, progress),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if start.elapsed().as_secs() >= timeout_secs {
                    timed_out = true;
                    // Kill the whole process group (child is session leader):
                    // agent CLIs spawn test servers/helpers that must not survive.
                    kill_process_group(child_pid, 15); // SIGTERM
                    let grace = Instant::now();
                    loop {
                        match rx.recv_timeout(Duration::from_millis(100)) {
                            Ok(line) => append_capped(&mut log, &mut truncated, &line, progress),
                            Err(mpsc::RecvTimeoutError::Timeout) => {
                                if grace.elapsed().as_secs() >= 2 {
                                    kill_process_group(child_pid, 9); // SIGKILL
                                    let _ = child.kill();
                                    break;
                                }
                                if matches!(child.try_wait(), Ok(Some(_))) {
                                    break;
                                }
                            }
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    if !timed_out {
        for h in handles {
            let _ = h.join();
        }
    }
    // On timeout, reader threads are detached (not joined): a surviving
    // pipe holder must not be able to block the orchestrator forever.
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
    // lstat: only create when truly absent (never write through a symlink)
    if std::fs::symlink_metadata(&handoff).is_err() {
        if let Some(parent) = handoff.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tpl = crate::team::file("docs/handoffs/HANDOFF_TEMPLATE.md").unwrap_or(HANDOFF_TEMPLATE);
        let _ = std::fs::write(&handoff, tpl.replace("<task>", slug));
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

    let handoff_before = if CHECK_ROLES.contains(&role) {
        read_handoff(&opts.project, &opts.slug)
    } else {
        String::new()
    };

    if cli != "fake" && adapters::is_custom_cli(&opts.project, &cli) && !opts.trust_project_config {
        let msg = format!("custom CLI '{}' refused: .orchestra/agents.json is executable config shipped with this project. Pass --trust-project-config (or enable dashboard trust) only for projects you trust.\n", cli);
        progress(&msg);
        let dir = run_dir(&opts.project, &meta.id);
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join(&log_name), &msg);
        record.status = "failed".to_string();
        record.exit_code = 126;
        record.ended_at = now_unix();
        meta.steps.push(record);
        write_meta(&opts.project, meta);
        return 126;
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
        let mut step_env = if adapters::is_custom_cli(&opts.project, &cli) {
            // Project-defined binaries get a scrubbed environment: runtime
            // basics plus endpoint-derived vars only (no inherited shell secrets).
            let mut m = HashMap::new();
            for k in ["PATH", "HOME", "USER", "LOGNAME", "SHELL", "TERM", "LANG", "LC_ALL", "LC_CTYPE", "TMPDIR", "SSL_CERT_FILE", "SSL_CERT_DIR", "NODE_EXTRA_CA_CERTS"] {
                if let Ok(v) = std::env::var(k) {
                    m.insert(k.to_string(), v);
                }
            }
            m
        } else {
            env.clone()
        };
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
        // Only verdict text appended by THIS step counts: pre-existing or
        // dev-planted PASS lines earlier in the handoff must not satisfy the gate.
        let text = read_handoff(&opts.project, &opts.slug);
        let appended: &str = if text.starts_with(&handoff_before) {
            &text[handoff_before.len()..]
        } else {
            &text[..]
        };
        let mut verdict = last_verdict(appended, role);
        if verdict.is_none() && cli != "fake" {
            // Some CLIs run checkers in read-only sandboxes (Claude tools list,
            // Codex sandbox_mode=read-only, Antigravity tool allowlist), so the
            // checker returns its report/verdict in stdout instead of editing
            // the handoff. Persist its own output tail so shared memory + gate
            // still work without granting those roles code-write access.
            if let Ok(raw_log) = std::fs::read_to_string(&log_path) {
                let cleaned = strip_ansi(&raw_log);
                if let Some(v) = last_verdict(&cleaned, role) {
                    let (heading, label) = match role {
                        "qa" => ("## QA report", "QA:"),
                        "security" => ("## Security report", "SECURITY:"),
                        "reviewer" => ("## Review", "REVIEW:"),
                        _ => ("## Report", "VERDICT:"),
                    };
                    let tail = tail_bytes(&cleaned, 24 * 1024).trim();
                    if !tail.is_empty() {
                        let section = format!(
                            "\n\n{} (captured from {} output; read-only sandbox)\n\n{}\n\n{} {}\n",
                            heading, cli, tail, label, v
                        );
                        if adapters::append_handoff(&opts.project, &opts.slug, &section).is_ok() {
                            progress(&format!(
                                "[orch] note: {} could not write the handoff; captured its report + verdict from output\n",
                                cli
                            ));
                            verdict = Some(v);
                        }
                    }
                }
            }
        }
        record.verdict = verdict.unwrap_or_default();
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
    let id = opts.id.clone().unwrap_or_else(|| {
        if opts.dry_run {
            peek_run_id(&opts.project, &opts.slug)
        } else {
            new_run_id(&opts.project, &opts.slug)
        }
    });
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
    let loaded_endpoints = config::load_endpoints(&opts.project);
    let endpoints = if opts.trust_project_config {
        loaded_endpoints
    } else {
        for ep in &loaded_endpoints {
            progress(&format!("[orch] endpoint {} -> {} NOT applied (project config untrusted; pass --trust-project-config to apply)\n", ep.cli, ep.base_url));
        }
        Vec::new()
    };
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
                let step_idx_before = meta.steps.len();
                let code = run_one_step(&mut meta, opts, role, role, "", &env, &endpoints, progress);
                // Gate requires BOTH a zero exit from the checker AND a fresh
                // verdict appended by that checker (see run_one_step snapshot).
                let verdict = meta.steps.get(step_idx_before)
                    .map(|s| s.verdict.clone())
                    .filter(|v| !v.is_empty());
                let passed = code == 0 && verdict_passed(role, verdict.as_deref());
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

    // Install the full team-agent scaffold (OpenCode/Claude/Codex/Antigravity
    // agents, commands, skills, team docs/scripts, AGENTS.md, opencode.jsonc)
    // from the embedded snapshot so real role agents work immediately.
    let (created, skipped, refused) = crate::team::install(project);
    actions.push(format!(
        "team scaffold: {} created, {} kept (existing), {} refused (symlink/write error)",
        created, skipped, refused
    ));
    if created > 0 {
        actions.push("  agents: .opencode/agents/*.md + .claude/.codex/.agents adapters, 7 commands, 5 skills".to_string());
        actions.push("  rules/docs: AGENTS.md, opencode.jsonc, docs/process/workflow.md, docs/handoffs/HANDOFF_TEMPLATE.md".to_string());
        actions.push("  scripts: scripts/orchestrate.py, scripts/sync-adapters.py (team template snapshot)".to_string());
    }

    // Defensive fallback if the embedded snapshot ever lacks core files.
    let mk = |rel: &str, content: &str, actions: &mut Vec<String>| {
        let path = project.join(rel);
        if path.exists() {
            return;
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, content);
        actions.push(format!("created fallback: {}", rel));
    };
    mk("docs/plans/.gitkeep", "# Plans live here: docs/plans/<task-slug>.md\n", &mut actions);
    mk("docs/handoffs/HANDOFF_TEMPLATE.md", HANDOFF_TEMPLATE, &mut actions);
    mk(
        "AGENTS.md",
        "# Project agent rules\n\nWorkflow: planner -> dev -> qa -> security -> reviewer -> human approves PR.\nShared memory between tools/agents: docs/plans/<task>.md and docs/handoffs/<task>.md - read them before acting, update the handoff before finishing.\nNo secrets in git. Never push/deploy without human approval.\n",
        &mut actions,
    );

    // .gitignore: ensure local state + secret-shaped files stay ignored.
    const REQUIRED_IGNORES: &[&str] = &[
        ".orchestra/",
        ".env.local",
        ".env",
        ".env.*",
        "!.env.example",
        "*.key",
        "*.pem",
        "__pycache__/",
        "*.log",
        "node_modules/",
        ".orchestrator/",
        ".claude/settings.json",
        ".claude/settings.local.json",
        ".agents/mcp_config.json",
        ".codex/auth.json",
        ".npmrc",
        ".netrc",
        "*.tfstate",
        "id_rsa*",
        "*.p12",
        "*.pfx",
        "credentials*.json",
    ];
    let gi = project.join(".gitignore");
    let is_symlink = std::fs::symlink_metadata(&gi)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    if is_symlink {
        actions.push("refused: .gitignore is a symlink (not modifying)".to_string());
        return actions;
    }
    match std::fs::read_to_string(&gi) {
        Ok(existing) => {
            // Each required line is ensured independently (audit CI-5):
            // a file containing only ".orchestra/" must still gain the rest.
            let present: Vec<&str> = existing.lines().map(|l| l.trim()).collect();
            let missing: Vec<&str> = REQUIRED_IGNORES
                .iter()
                .copied()
                .filter(|line| !present.contains(line))
                .collect();
            if missing.is_empty() {
                actions.push("skip (exists): .gitignore already covers orchestra/secret patterns".to_string());
            } else {
                if let Ok(mut f) = OpenOptions::new().append(true).open(&gi) {
                    if !existing.is_empty() && !existing.ends_with('\n') {
                        let _ = writeln!(f);
                    }
                    for line in &missing {
                        let _ = writeln!(f, "{}", line);
                    }
                }
                actions.push(format!("updated: .gitignore (+{})", missing.join(", ")));
            }
        }
        Err(_) => {
            let mut body = REQUIRED_IGNORES.join("\n");
            body.push('\n');
            let _ = std::fs::write(&gi, body);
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
            trust_project_config: false,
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
            trust_project_config: false,
        };
        let meta = run(&opts, &|_| {});
        assert_eq!(meta.status, "needs_human");
        let raw = approve(&dir, &meta.id, "accepted risk for demo").unwrap();
        assert!(raw.contains("accepted_by_human"));
        assert!(raw.contains("accepted risk for demo"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
