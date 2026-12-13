use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const ROLES: [&str; 6] = ["planner", "dev", "qa", "security", "reviewer", "summary"];
pub const CHECK_ROLES: [&str; 3] = ["qa", "security", "reviewer"];

pub fn slugify(task: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = true; // also trims leading dashes
    for ch in task.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            last_dash = false;
        } else if !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    let trimmed = slug.trim_end_matches('-');
    let mut parts: Vec<&str> = trimmed.split('-').filter(|s| !s.is_empty()).collect();
    parts.truncate(8);
    let out = parts.join("-");
    if out.is_empty() { "task".to_string() } else { out }
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Minimal JSON string escaping (we hand-write JSON; no serde dependency).
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub fn json_str(s: &str) -> String {
    format!("\"{}\"", json_escape(s))
}

/// Extract a string field from our own simple JSON objects: `"key":"value"`.
/// Handles the escapes json_escape produces. Returns None if absent/malformed.
pub fn extract_json_string(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let idx = text.find(&needle)?;
    let rest = &text[idx + needle.len()..];
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = rest[1..].chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    let code = u32::from_str_radix(&hex, 16).ok()?;
                    out.push(char::from_u32(code)?);
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

pub fn extract_json_bool(text: &str, key: &str) -> bool {
    let needle = format!("\"{}\"", key);
    if let Some(idx) = text.find(&needle) {
        let rest = text[idx + needle.len()..].trim_start();
        if let Some(rest) = rest.strip_prefix(':') {
            return rest.trim_start().starts_with("true");
        }
    }
    false
}

pub fn extract_json_u64(text: &str, key: &str) -> u64 {
    let needle = format!("\"{}\"", key);
    if let Some(idx) = text.find(&needle) {
        let rest = text[idx + needle.len()..].trim_start();
        if let Some(rest) = rest.strip_prefix(':') {
            let digits: String = rest.trim_start().chars().take_while(|c| c.is_ascii_digit()).collect();
            return digits.parse().unwrap_or(0);
        }
    }
    0
}

/// Last verdict of a gated role in handoff text: QA: PASS/FAIL etc.
pub fn last_verdict(text: &str, role: &str) -> Option<String> {
    let (label, values): (&str, &[&str]) = match role {
        "qa" => ("QA:", &["PASS", "FAIL"]),
        "security" => ("SECURITY:", &["PASS", "FAIL"]),
        "reviewer" => ("REVIEW:", &["APPROVE", "REQUEST CHANGES"]),
        _ => return None,
    };
    // Scan every occurrence; skip placeholders like "QA: PASS | FAIL" / "QA: PASS or FAIL".
    let mut best: Option<(usize, &str)> = None;
    for value in values {
        for needle in [format!("{} {}", label, value), format!("{}{}", label, value)] {
            let mut start = 0usize;
            while let Some(rel) = text[start..].find(&needle) {
                let pos = start + rel;
                let after = &text[pos + needle.len()..];
                let placeholder = after.starts_with(" |")
                    || after.starts_with('|')
                    || after.starts_with("/FAIL")
                    || after.starts_with("/PASS")
                    || after.starts_with(" or ");
                if !placeholder && best.map_or(true, |(p, _)| pos > p) {
                    best = Some((pos, value));
                }
                start = pos + needle.len();
            }
        }
    }
    best.map(|(_, v)| v.to_string())
}

pub fn verdict_passed(_role: &str, verdict: Option<&str>) -> bool {
    matches!(verdict, Some("PASS") | Some("APPROVE"))
}

/// Parse a .env.local-style file. Values are secrets: callers must not log them.
pub fn load_env_file(path: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Ok(text) = std::fs::read_to_string(path) else { return out };
    for raw in text.lines() {
        let mut line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("export ") {
            line = rest.trim();
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim().to_string();
            let mut val = v.trim().to_string();
            if val.len() >= 2 {
                let bytes = val.as_bytes();
                if (bytes[0] == b'"' && bytes[val.len() - 1] == b'"')
                    || (bytes[0] == b'\'' && bytes[val.len() - 1] == b'\'')
                {
                    val = val[1..val.len() - 1].to_string();
                }
            }
            if !key.is_empty() {
                out.push((key, val));
            }
        }
    }
    out
}

pub const HANDOFF_TEMPLATE: &str = r#"# Handoff: <task>

Plan: `docs/plans/<task>.md`

## Status
- Stage: planning | dev | qa | security | review | done
- Next step:

## Dev summary
- Changed:
- Tests run:
- Known gaps/risks:

## QA report
QA: <PASS|FAIL>

## Security report
SECURITY: <PASS|FAIL>

## Review
REVIEW: <APPROVE|REQUEST CHANGES>

## Open risks / human decisions needed
-
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugify_basic() {
        assert_eq!(slugify("Add Rate Limiting to Login!!"), "add-rate-limiting-to-login");
        assert_eq!(slugify("  --Fix   token_expiry bug--"), "fix-token-expiry-bug");
        assert_eq!(slugify("!!!"), "task");
        assert_eq!(slugify("one two three four five six seven eight nine ten"), "one-two-three-four-five-six-seven-eight");
    }

    #[test]
    fn verdicts_last_wins() {
        assert_eq!(last_verdict("QA: FAIL\nthen QA: PASS", "qa").as_deref(), Some("PASS"));
        assert_eq!(last_verdict("SECURITY:PASS", "security").as_deref(), Some("PASS"));
        assert_eq!(last_verdict("REVIEW: REQUEST CHANGES", "reviewer").as_deref(), Some("REQUEST CHANGES"));
        assert_eq!(last_verdict("nothing here", "qa"), None);
        // placeholders must never count as a verdict
        assert_eq!(last_verdict("QA: PASS | FAIL", "qa"), None);
        assert_eq!(last_verdict("QA: PASS | FAIL\nQA: FAIL", "qa").as_deref(), Some("FAIL"));
        assert!(verdict_passed("qa", Some("PASS")));
        assert!(!verdict_passed("qa", Some("FAIL")));
    }

    #[test]
    fn json_extract_roundtrip() {
        let s = format!("{{\"task\":{},\"n\":42,\"fake\":true}}", json_str("Fix \"quoted\" bug"));
        assert_eq!(extract_json_string(&s, "task").as_deref(), Some("Fix \"quoted\" bug"));
        assert_eq!(extract_json_u64(&s, "n"), 42);
        assert!(extract_json_bool(&s, "fake"));
        assert!(!extract_json_bool(&s, "missing"));
    }
}
