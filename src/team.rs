//! Team-agent scaffold embedded from `assets/team` (a vendored snapshot of
//! `agentx-cloud/team-agent-template`). Installed by `orchestra init` so a
//! fresh project can run real role agents immediately.

use std::path::Path;

include!(concat!(env!("OUT_DIR"), "/team_assets.rs"));

pub fn file(rel: &str) -> Option<&'static str> {
    TEAM_FILES
        .iter()
        .find(|(r, _)| *r == rel)
        .map(|(_, c)| *c)
}

/// True when any existing component of the target path is a symlink. Refuse to
/// write through such paths so `init` can never write outside the project.
fn has_symlink_component(project: &Path, rel: &str) -> bool {
    let mut cur = project.to_path_buf();
    for part in rel.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return true;
        }
        cur.push(part);
        match std::fs::symlink_metadata(&cur) {
            Ok(md) => {
                if md.file_type().is_symlink() {
                    return true;
                }
            }
            Err(_) => break, // remaining components do not exist yet
        }
    }
    false
}

#[cfg(unix)]
fn make_executable(path: &Path, rel: &str) {
    if rel.starts_with("scripts/") && (rel.ends_with(".py") || rel.ends_with(".sh")) {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(md) = std::fs::metadata(path) {
            let mut perms = md.permissions();
            perms.set_mode(0o755);
            let _ = std::fs::set_permissions(path, perms);
        }
    }
}

#[cfg(not(unix))]
fn make_executable(_path: &Path, _rel: &str) {}

/// Install the team scaffold into `project` without overwriting existing files.
/// Returns `(created, skipped_existing, refused)`.
pub fn install(project: &Path) -> (usize, usize, usize) {
    let mut created = 0usize;
    let mut skipped = 0usize;
    let mut refused = 0usize;
    for (rel, content) in TEAM_FILES {
        if has_symlink_component(project, rel) {
            refused += 1;
            continue;
        }
        let path = project.join(rel);
        if path.exists() || std::fs::symlink_metadata(&path).is_ok() {
            skipped += 1;
            continue;
        }
        if let Some(parent) = path.parent() {
            if std::fs::create_dir_all(parent).is_err() {
                refused += 1;
                continue;
            }
        }
        match std::fs::write(&path, content) {
            Ok(_) => {
                make_executable(&path, rel);
                created += 1;
            }
            Err(_) => refused += 1,
        }
    }
    (created, skipped, refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_scaffold_is_complete() {
        for rel in [
            "AGENTS.md",
            "opencode.jsonc",
            "docs/process/workflow.md",
            "docs/handoffs/HANDOFF_TEMPLATE.md",
            ".opencode/agents/planner.md",
            ".opencode/agents/dev.md",
            ".opencode/agents/qa.md",
            ".opencode/agents/security.md",
            ".opencode/agents/reviewer.md",
            ".opencode/agents/lead.md",
            ".opencode/agents/orchestrator.md",
            ".opencode/commands/orchestrate.md",
            ".agents/skills/qa-testing/SKILL.md",
            ".agents/skills/in-session-orchestration/SKILL.md",
            ".claude/skills/in-session-orchestration/SKILL.md",
            ".claude/agents/reviewer.md",
            ".codex/agents/qa.toml",
            ".agents/agents/security.md",
            "scripts/orchestrate.py",
            "scripts/sync-adapters.py",
        ] {
            assert!(file(rel).is_some(), "missing embedded team file: {}", rel);
        }
        assert!(TEAM_FILES.len() >= 76);
    }

    #[test]
    fn install_is_idempotent_and_refuses_symlinks() {
        let dir = std::env::temp_dir().join(format!(
            "orch-team-test-{}-{}",
            std::process::id(),
            crate::util::now_unix()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let (created, skipped, refused) = install(&dir);
        assert!(created >= 70);
        assert_eq!(skipped, 0);
        assert_eq!(refused, 0);
        assert!(dir.join(".opencode/agents/reviewer.md").is_file());
        assert!(dir.join(".agents/skills/secure-coding/SKILL.md").is_file());
        let (created2, skipped2, refused2) = install(&dir);
        assert_eq!(created2, 0);
        assert_eq!(skipped2, created);
        assert_eq!(refused2, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn install_does_not_write_through_symlink() {
        let dir = std::env::temp_dir().join(format!(
            "orch-team-link-{}-{}",
            std::process::id(),
            crate::util::now_unix()
        ));
        let outside = std::env::temp_dir().join(format!(
            "orch-team-out-{}-{}",
            std::process::id(),
            crate::util::now_unix()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join(".opencode")).unwrap();
        let (_c, _s, refused) = install(&dir);
        assert!(refused >= 1);
        assert!(!outside.join("agents").exists());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&outside);
    }
}
