#!/usr/bin/env python3
"""Team orchestrator - runs planner -> dev -> qa -> security -> reviewer -> summary
directly inside the OpenCode CLI (headless `opencode run --agent <role>`).

It enforces the gates from AGENTS.md: QA / SECURITY must PASS and REVIEW must
APPROVE, otherwise it loops back to `dev` (configurable) and re-checks.
It NEVER pushes, deploys, or merges - the final step is a human decision.

Examples:
  python3 scripts/orchestrate.py "Add rate limiting to login endpoint"
  python3 scripts/orchestrate.py "Fix token expiry bug" --dry-run
  python3 scripts/orchestrate.py "Fix token expiry bug" --from-step qa
  python3 scripts/orchestrate.py "Fix token expiry bug" --model anthropic/claude-sonnet-5-5#high
  python3 scripts/orchestrate.py "Fix token expiry bug" --fix-rounds 2

Exit codes: 0 = all gates passed, 2 = a gate failed after fix rounds, 1 = a step crashed/timed out.
Other runners (claude/codex/agy) are EXPERIMENTAL best-effort wrappers - see docs/orchestrator.md.
"""
import argparse
import os
import re
import shlex
import shutil
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STEPS = ["plan", "dev", "qa", "security", "review", "summary"]
STEP_AGENT = {
    "plan": "planner", "dev": "dev", "qa": "qa",
    "security": "security", "review": "reviewer", "summary": "lead",
}
GATE_CHECKS = ["qa", "security", "review"]  # steps with PASS/FAIL gates


def slugify(task: str) -> str:
    slug = re.sub(r"[^a-z0-9]+", "-", task.lower()).strip("-")
    return "-".join(slug.split("-")[:8]) or "task"


_ANSI_RE = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]")
_VERDICT_HEAD = {"qa": "QA:", "security": "SECURITY:", "review": "REVIEW:"}
_REPORT_HEAD = {"qa": "## QA report", "security": "## Security report", "review": "## Review"}


def strip_ansi(text: str) -> str:
    return _ANSI_RE.sub("", text)


_VERDICT_PUNCT = " \t\r\n*`'\"_"


def _starts_alternative(s: str) -> bool:
    return s.lstrip().startswith(("|", "/", "or ", "for pass", "for fail", "(pass)", "(fail)"))


def _is_placeholder_after(after: str) -> bool:
    """True when a verdict word is part of a template/prompt placeholder such as
    'QA: PASS | FAIL', '`QA: PASS` or `QA: FAIL`', '**QA: PASS** | ...'."""
    return _starts_alternative(after) or _starts_alternative(after.strip(_VERDICT_PUNCT))


def _is_placeholder_before(before: str) -> bool:
    """True for the second alternative of a list ('... or `QA: FAIL`')."""
    b = before.strip(_VERDICT_PUNCT).rstrip()
    return b.endswith((" or", "|", "/"))


def last_verdict(text: str, kind: str):
    pats = {
        "qa": r"QA:\s*(PASS|FAIL)",
        "security": r"SECURITY:\s*(PASS|FAIL)",
        "review": r"REVIEW:\s*(APPROVE|REQUEST CHANGES)",
    }
    best = None
    for m in re.finditer(pats[kind], text):
        if _is_placeholder_after(text[m.end():]) or _is_placeholder_before(text[:m.start()]):
            continue
        best = m.group(1)
    return best


def persist_checker_output(handoff: Path, step: str, output: str):
    """Read-only CLI sandboxes (Claude/Codex/Antigravity, or a blocked edit)
    cannot append to the handoff themselves. Capture a verdict from the
    checker's own output and persist the report tail so the shared handoff and
    the gate still work without granting those roles code-write access."""
    cleaned = strip_ansi(output)
    verdict = last_verdict(cleaned, step)
    if not verdict:
        return None
    tail = cleaned[-24000:].strip()
    if not tail:
        return None
    with handoff.open("a", encoding="utf-8") as f:
        f.write(f"\n\n{_REPORT_HEAD[step]} (captured from checker output)\n\n{tail}\n"
                f"{_VERDICT_HEAD[step]} {verdict}\n")
    return verdict


_DANGEROUS_ENV_EXACT = {
    "PATH", "HOME", "USER", "LOGNAME", "SHELL", "TERM", "BASH_ENV", "ENV", "ZDOTDIR",
    "NODE_OPTIONS", "NODE_PATH", "PYTHONPATH", "PYTHONSTARTUP", "PYTHONHOME",
    "RUBYOPT", "RUBYLIB", "PERL5OPT", "PERL5LIB", "GIT_SSH_COMMAND", "GIT_CONFIG",
    "GIT_CONFIG_COUNT", "GIT_CONFIG_PARAMETERS", "GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM",
    "SSH_AUTH_SOCK", "CODEX_HOME", "DSH_HOME", "CLAUDE_CONFIG_DIR",
    "OPENCODE_CONFIG", "OPENCODE_CONFIG_CONTENT", "OPENCODE_CLI_CONFIG_CONTENT",
    "XDG_CONFIG_HOME", "CARGO_HOME", "RUSTUP_HOME", "GOPATH", "GOPROXY",
}


def _is_safe_env_key(key: str) -> bool:
    """Only credential/endpoint-style names may be loaded from a project .env.local
    file (audit T7): loader/interpreter/config-redirect variables are refused."""
    if not key or not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", key):
        return False
    if key in _DANGEROUS_ENV_EXACT or key.startswith(("LD_", "DYLD_", "npm_config_")) or key.endswith("_PRELOAD"):
        return False
    exact = {"TEAM_API_KEY", "OPENAI_API_KEY", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN",
             "ANTHROPIC_BASE_URL", "GEMINI_API_KEY", "GOOGLE_API_KEY", "TEAM_GATEWAY_BASE_URL",
             "OPENCODE_TEAM_BASE_URL"}
    return (key in exact
            or key.endswith(("_API_KEY", "_API_TOKEN", "_AUTH_TOKEN", "_TOKEN", "_BASE_URL", "_SECRET"))
            or key.startswith(("ANTHROPIC_", "OPENAI_", "TEAM_")))


def load_env_file(path: Path):
    """Parse KEY=VAL lines (.env.local style), filtered by _is_safe_env_key.
    Returns (vars, skipped_key_names). Values are for child processes only - never printed/logged."""
    out = {}
    skipped = []
    if not path.exists():
        return out, skipped
    for raw in path.read_text(encoding="utf-8", errors="ignore").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("export "):
            line = line[len("export "):].lstrip()
        if "=" not in line:
            continue
        key, _, val = line.partition("=")
        key, val = key.strip(), val.strip()
        if len(val) >= 2 and val[0] == val[-1] and val[0] in ("'", '"'):
            val = val[1:-1]
        if not key:
            continue
        if _is_safe_env_key(key):
            out[key] = val
        else:
            skipped.append(key)
    return out, skipped


def build_prompt(step: str, task: str, slug: str, extra: str = "") -> str:
    plan = f"docs/plans/{slug}.md"
    handoff = f"docs/handoffs/{slug}.md"
    base = (
        f"Task: {task}\nPlan file: {plan}\nHandoff file: {handoff}\n"
        "Read AGENTS.md first. "
    )
    prompts = {
        "plan": base + f"Explore the code and write the plan to {plan} using the "
                      "planning-and-handoffs skill (acceptance criteria, files, exact test commands, risks).",
        "dev": base + f"Implement {plan} on a task branch. Add/update tests for every criterion, "
                      "run the plan's test commands, and update the handoff with real results. Do not push.",
        "qa": base + "Run the real test commands for every acceptance criterion, probe edge/error "
                      f"paths, and append your QA report ending with the verdict line 'QA: PASS' or "
                      f"'QA: FAIL' to {handoff}. If your sandbox cannot write files, return the full "
                      "report ending with the verdict line in your final reply. Shell commands may be "
                      "allowlisted per single command: run one allowed command per call (no &&, ;, |).",
        "security": base + "Audit the git diff for secrets, vulnerable dependencies, injection, and "
                      f"broken authN/authZ. Append the report ending with 'SECURITY: PASS' or "
                      f"'SECURITY: FAIL' to {handoff}. Never print actual secret values. If your sandbox "
                      "cannot write files, return the full report ending with the verdict line in your "
                      "final reply. Shell commands may be allowlisted per single command: run one "
                      "allowed command per call (no &&, ;, |).",
        "review": base + f"Review the git diff against {plan}. Append findings to {handoff} ending with "
                      "'REVIEW: APPROVE' or 'REVIEW: REQUEST CHANGES'. If your sandbox cannot write files, "
                      "return the full report ending with the verdict line in your final reply. Shell "
                      "commands may be allowlisted per single command: run one allowed command per call "
                      "(no &&, ;, |).",
        "summary": base + f"Summarize for a human PR decision in {handoff}: criteria met/unmet, test "
                      "results, security/QA/review verdicts, remaining risks, and the exact commands "
                      "a human should run to push and open the PR. Do not push or deploy.",
    }
    if extra:
        prompts[step] += "\nFix round context: " + extra
    return prompts[step]


def build_command(runner: str, step: str, prompt: str, slug: str,
                  model: str | None, auto: bool) -> list[str]:
    if model and (model.startswith("-") or any(c.isspace() or ord(c) < 32 for c in model)):
        raise SystemExit(f"invalid --model value {model!r}: must not start with '-' or contain whitespace/control characters")
    role = STEP_AGENT[step]
    if runner == "opencode":
        cmd = ["opencode", "run", "--agent", role,
               "--title", f"orch:{slug}:{step}"]
        if model:
            cmd += [f"--model={model}"]
        if auto:
            cmd += ["--auto"]
        return cmd + [prompt]
    if runner == "claude":  # EXPERIMENTAL: prompt-based, verify `claude --help`
        p = f"Act as the '{role}' agent defined in .claude/agents/{role}.md and follow AGENTS.md.\n" + prompt
        cmd = ["claude", "-p", p]
        return cmd + ([f"--model={model}"] if model else [])
    if runner == "codex":  # EXPERIMENTAL: verify `codex exec --help`
        p = f"Act as the '{role}' agent defined in .codex/agents/{role}.toml and follow AGENTS.md.\n" + prompt
        cmd = ["codex", "exec"]
        if model:
            cmd += [f"--model={model}"]
        return cmd + [p]
    if runner == "agy":  # EXPERIMENTAL: verify `agy --help` (Antigravity CLI)
        p = f"Act as the '{role}' agent defined in .agents/agents/{role}.md and follow AGENTS.md.\n" + prompt
        return ["agy", "-p", p]
    raise SystemExit(
        "Runner 'dsh' has no verified headless prompt command in its current "
        "docs (developer preview). Use --runner opencode/claude/codex/agy, "
        "or drive DSH via its Web UI / ACP profile. See docs/orchestrator.md.")


def preflight(runner: str) -> list[str]:
    notes = []
    binary = {"opencode": "opencode", "claude": "claude", "codex": "codex", "agy": "agy"}.get(runner, runner)
    if not shutil.which(binary):
        sys.exit(f"[orch] ERROR: '{binary}' not found in PATH. Install/sign in first (see README), "
                 f"or use --runner opencode. For a command preview without this tool, use --dry-run.")
    notes.append(f"runner binary OK: {shutil.which(binary)}")
    for required in ("AGENTS.md", ".opencode/agents/lead.md", ".agents/skills/qa-testing/SKILL.md"):
        if not (ROOT / required).exists():
            notes.append(f"WARNING: {required} missing - run from the template/project root, "
                         "or copy the template folders into your repo (see README).")
    if shutil.which("git"):
        branch = subprocess.run(["git", "branch", "--show-current"], cwd=ROOT,
                                capture_output=True, text=True).stdout.strip()
        if branch in ("main", "master", ""):
            notes.append(f"WARNING: git branch is '{branch or '(detached/none)'}'. "
                         "Recommended: work on a task branch/worktree before dev edits code.")
        status = subprocess.run(["git", "status", "--porcelain"], cwd=ROOT,
                                capture_output=True, text=True).stdout.strip()
        if status:
            notes.append("NOTE: working tree already has changes:\n" +
                         "\n".join("  " + ln for ln in status.splitlines()[:20]))
    else:
        notes.append("NOTE: git not found - branch/commit steps are skipped by this script anyway "
                     "(it never commits or pushes).")
    return notes


def ensure_skeleton(slug: str, dry_run: bool):
    plan = ROOT / "docs" / "plans" / f"{slug}.md"
    handoff = ROOT / "docs" / "handoffs" / f"{slug}.md"
    actions = []
    if not handoff.exists():
        actions.append(f"would create handoff {handoff.relative_to(ROOT)} from HANDOFF_TEMPLATE.md"
                       if dry_run else f"created handoff {handoff.relative_to(ROOT)}")
        if not dry_run:
            tpl = ROOT / "docs" / "handoffs" / "HANDOFF_TEMPLATE.md"
            text = tpl.read_text(encoding="utf-8") if tpl.exists() else "# Handoff: <task>\n"
            handoff.parent.mkdir(parents=True, exist_ok=True)
            handoff.write_text(text.replace("<task>", slug), encoding="utf-8")
    if not plan.exists():
        actions.append(f"plan {plan.relative_to(ROOT)} will be written by the planner step")
        if not dry_run:
            plan.parent.mkdir(parents=True, exist_ok=True)
    return handoff, actions


def run_step(step: str, task: str, slug: str, runner: str, model, auto,
             timeout: int, log_file, dry_run: bool, extra: str = "", env=None) -> int:
    """Returns process exit code (0 ok). In dry-run, prints the command only."""
    prompt = build_prompt(step, task, slug, extra)
    cmd = build_command(runner, step, prompt, slug, model, auto)
    print(f"\n[orch] === step {step} (agent={STEP_AGENT[step]}, runner={runner}) ===")
    print(f"[orch] $ {shlex.join(cmd)}")
    if dry_run:
        return 0
    log_file.write(f"\n=== {step}: {shlex.join(cmd)}\n")
    log_file.flush()
    import selectors
    import signal

    def kill_group(sig):
        try:
            os.killpg(proc.pid, sig)  # start_new_session => pgid == pid
        except Exception:
            try:
                proc.kill()
            except Exception:
                pass

    try:
        proc = subprocess.Popen(cmd, cwd=ROOT, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, bufsize=0, env=env,
                                start_new_session=True)
    except FileNotFoundError:
        print(f"[orch] ERROR: command binary not found: {cmd[0]}")
        return 127
    start = time.time()
    timed_out = False
    sel = selectors.DefaultSelector()
    sel.register(proc.stdout, selectors.EVENT_READ)
    try:
        while True:
            if proc.poll() is not None:
                try:
                    while True:
                        chunk = os.read(proc.stdout.fileno(), 4096)
                        if not chunk:
                            break
                        text = chunk.decode(errors="ignore")
                        print(text, end="")
                        log_file.write(text)
                except OSError:
                    pass
                break
            for key, _ in sel.select(timeout=0.2):
                try:
                    chunk = os.read(key.fd, 4096)
                except OSError:
                    chunk = b""
                if chunk:
                    text = chunk.decode(errors="ignore")
                    print(text, end="")
                    log_file.write(text)
                    log_file.flush()
            if time.time() - start > timeout:
                timed_out = True
                kill_group(signal.SIGTERM)
                grace = time.time()
                while time.time() - grace < 2:
                    if proc.poll() is not None:
                        break
                    try:
                        for key, _ in sel.select(timeout=0.1):
                            chunk = os.read(key.fd, 4096)
                            if chunk:
                                text = chunk.decode(errors="ignore")
                                print(text, end="")
                                log_file.write(text)
                    except Exception:
                        break
                kill_group(signal.SIGKILL)
                print(f"[orch] TIMEOUT after {timeout}s in step {step} (process group killed)")
                log_file.write(f"TIMEOUT step={step}\n")
                break
        sel.close()
        if timed_out:
            try:
                proc.wait(timeout=5)
            except Exception:
                pass
            return 124
        return proc.wait()
    except KeyboardInterrupt:
        kill_group(signal.SIGTERM)
        print("\n[orch] interrupted by user")
        raise


def gate_passed(step: str, handoff: Path, before_len: int = 0, exit_code: int = 0) -> tuple[bool, str | None]:
    """(passed, verdict). plan gate = plan file exists; other gates require a
    verdict appended AFTER before_len (snapshot taken before the checker ran)
    AND a zero checker exit code - stale/planted PASS lines cannot pass."""
    if step == "plan":
        slug = handoff.stem
        exists = (ROOT / "docs" / "plans" / f"{slug}.md").exists()
        return exists, ("exists" if exists else None)
    text = handoff.read_text(encoding="utf-8", errors="ignore") if handoff.exists() else ""
    appended = text[before_len:] if len(text) >= before_len else text
    verdict = last_verdict(appended, step)
    passed = exit_code == 0 and verdict in ("PASS", "APPROVE")
    return passed, verdict


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("task", help="task description, e.g. 'Add rate limiting to login'")
    ap.add_argument("--slug", help="short task slug (default: derived from task)")
    ap.add_argument("--runner", default="opencode",
                    choices=["opencode", "claude", "codex", "agy", "dsh"],
                    help="CLI to drive directly (default opencode; others experimental)")
    ap.add_argument("--model", help="model override passed to every step (provider/model#variant for OpenCode)")
    ap.add_argument("--from-step", choices=STEPS, default="plan",
                    help="resume from this step, skipping earlier ones (default plan)")
    ap.add_argument("--skip-summary", action="store_true", help="do not run the final lead summary step")
    ap.add_argument("--fix-rounds", type=int, default=1,
                    help="times to loop back to dev after a failed QA/security/review gate (default 1)")
    ap.add_argument("--timeout", type=int, default=1800, help="per-step timeout seconds (default 1800)")
    ap.add_argument("--auto", action="store_true",
                    help="OpenCode only: --auto (auto-approve non-denied permissions). "
                         "Use only in a sandbox/branch you control - default OFF.")
    ap.add_argument("--dry-run", action="store_true",
                    help="print the exact commands + preflight, execute/write nothing")
    ap.add_argument("--env-file", default=".env.local",
                    help="git-ignored env file (repo-relative) loaded into child CLI processes, "
                         "e.g. TEAM_API_KEY / ANTHROPIC_* for custom endpoints (default .env.local)")
    ap.add_argument("--no-env-file", action="store_true",
                    help="do not load --env-file; child CLIs inherit only your shell env")
    args = ap.parse_args()

    slug = args.slug or slugify(args.task)
    start_idx = STEPS.index(args.from_step)
    print(f"[orch] task={args.task!r} slug={slug} runner={args.runner} "
          f"from={args.from_step} fix_rounds={args.fix_rounds} dry_run={args.dry_run}")

    # Child CLI env: shell env wins; .env.local only fills missing keys. Names may be
    # printed for transparency, values never are.
    child_env = dict(os.environ)
    if args.no_env_file:
        print("[orch] env file disabled (--no-env-file); child CLIs use shell env only")
    else:
        env_path = Path(args.env_file)
        if not env_path.is_absolute():
            env_path = ROOT / env_path
        file_vars, skipped_env = load_env_file(env_path)
        loaded = [k for k, v in file_vars.items() if k not in os.environ]
        child_env.update({k: file_vars[k] for k in loaded})
        if skipped_env:
            print(f"[orch] env keys REFUSED from {env_path.name} (dangerous/non-credential names): "
                  f"{', '.join(sorted(set(skipped_env)))}")
        if file_vars:
            print(f"[orch] env keys from {env_path.name}: {', '.join(sorted(file_vars))} "
                  f"({len(loaded)} applied, shell values win; values hidden)")
        else:
            print(f"[orch] no env file at {env_path} (see .env.example) - child CLIs use shell env")

    handoff, actions = ensure_skeleton(slug, args.dry_run)
    for a in actions:
        print(f"[orch] {a}")
    if not args.dry_run:
        for note in preflight(args.runner):
            print(f"[orch] {note}")
    else:
        print(f"[orch] preflight skipped (dry-run); runner='{args.runner}'")

    log_path = ROOT / ".orchestrator" / f"{slug}.log"
    if not args.dry_run:
        log_path.parent.mkdir(parents=True, exist_ok=True)
    log_file = open(log_path, "a", encoding="utf-8") if not args.dry_run else open("/dev/null", "w")

    def step(name, extra=""):
        code = run_step(name, args.task, slug, args.runner, args.model, args.auto,
                        args.timeout, log_file, args.dry_run, extra, env=child_env)
        if not args.dry_run and code != 0:
            passed, verdict = gate_passed(name, handoff) if name in GATE_CHECKS + ["plan"] else (False, None)
            print(f"[orch] step {name} exited {code} (verdict={verdict})")
            if not passed and name not in GATE_CHECKS and name != "plan":
                return code  # hard crash outside gated steps
        return code

    exit_code = 0
    try:
        if start_idx <= STEPS.index("plan"):
            code = step("plan")
            if not args.dry_run:
                ok, _ = gate_passed("plan", handoff)
                if code != 0 or not ok:
                    print(f"[orch] PLAN GATE FAILED (exit={code}, plan file exists={ok}). Stopping before dev.")
                    exit_code = 1
                    raise SystemExit(exit_code)
        if start_idx <= STEPS.index("dev"):
            code = step("dev")
            if not args.dry_run and code != 0:
                print(f"[orch] DEV STEP FAILED (exit={code}). Stopping - inspect log: {log_path}")
                exit_code = 1
                raise SystemExit(exit_code)

        if not args.dry_run and start_idx > STEPS.index("dev"):
            print("[orch] resuming at check steps; plan/dev skipped per --from-step")

        # QA -> security -> review gates, with dev fix-loop
        for round_no in range(args.fix_rounds + 1):
            failed = []
            for check in GATE_CHECKS:
                if start_idx > STEPS.index(check) and round_no == 0 and args.from_step not in GATE_CHECKS + ["summary"]:
                    continue
                handoff_before_len = len(handoff.read_text(encoding="utf-8", errors="ignore")) if handoff.exists() else 0
                log_offset = log_path.stat().st_size if log_path.exists() else 0
                code = step(check)
                if args.dry_run:
                    continue
                passed, verdict = gate_passed(check, handoff, handoff_before_len, code)
                if verdict is None and code == 0:
                    # Fallback for read-only sandboxes: persist the checker's
                    # own final report/verdict from this step's output tail.
                    try:
                        log_file.flush()
                        with open(log_path, "rb") as lf:
                            lf.seek(log_offset)
                            step_output = lf.read().decode("utf-8", errors="ignore")
                    except OSError:
                        step_output = ""
                    if persist_checker_output(handoff, check, step_output):
                        passed, verdict = gate_passed(check, handoff, handoff_before_len, code)
                status = "PASS" if passed else "FAIL"
                print(f"[orch] gate {check}: {status} (verdict={verdict}, exit={code})")
                if not passed:
                    failed.append(f"{check} (verdict={verdict})")
            if args.dry_run or not failed:
                break
            if round_no < args.fix_rounds:
                print(f"[orch] gates failed: {', '.join(failed)} - fix round {round_no + 1}/{args.fix_rounds}, back to dev")
                code = step("dev", extra=f"Previous checks failed: {', '.join(failed)}. "
                                           f"Read the reports in {handoff}, fix ONLY those findings, "
                                           "re-run the relevant tests, and update the handoff.")
                if code != 0:
                    print(f"[orch] DEV FIX STEP FAILED (exit={code}). Stopping.")
                    exit_code = 1
                    break
            else:
                print(f"[orch] GATES FAILED after {args.fix_rounds} fix round(s): {', '.join(failed)}")
                exit_code = 2

        if not args.skip_summary and (args.dry_run or start_idx <= STEPS.index("summary")):
            step("summary")
    finally:
        log_file.close()

    if not args.dry_run:
        print(f"\n[orch] done. exit={exit_code} log={log_path} handoff={handoff.relative_to(ROOT)}")
        print("[orch] NEXT (human): review the handoff verdicts, then push/open the PR yourself. "
              "This script never pushes, deploys, or merges.")
    else:
        print("\n[orch] dry-run complete - nothing executed or written.")
    return exit_code


if __name__ == "__main__":
    sys.exit(main())
