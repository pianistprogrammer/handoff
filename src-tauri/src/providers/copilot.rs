use crate::model::*;
use crate::paths::Paths;
use crate::util::*;
use serde_json::Value;
use std::path::Path;

fn yaml_field(text: &str, key: &str) -> String {
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(&format!("{key}:")) {
            return rest.trim().trim_matches('"').to_string();
        }
    }
    String::new()
}

pub fn discover(p: &Paths) -> Vec<Session> {
    let root = p.copilot.join("session-state");
    let Ok(rd) = std::fs::read_dir(&root) else { return vec![] };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let dir = e.path();
        let events = dir.join("events.jsonl");
        if !events.is_file() {
            continue;
        }
        let ws = std::fs::read_to_string(dir.join("workspace.yaml")).unwrap_or_default();
        let id = {
            let y = yaml_field(&ws, "id");
            if y.is_empty() { e.file_name().to_string_lossy().to_string() } else { y }
        };
        let mut cwd = yaml_field(&ws, "cwd");
        let mut first_user = String::new();
        let mut n = 0;
        let _ = for_each_json_line(&events, |r| {
            n += 1;
            if cwd.is_empty() && r.get("type").and_then(Value::as_str) == Some("session.start") {
                cwd = r["data"]["context"]["cwd"].as_str().unwrap_or("").to_string();
            }
            if r.get("type").and_then(Value::as_str) == Some("user.message") && first_user.is_empty() {
                first_user = clean_text(r["data"]["content"].as_str().unwrap_or(""));
            }
            first_user.is_empty() && n < 2000
        });
        if first_user.is_empty() {
            continue;
        }
        let mut last_user = String::new();
        let mut last_ts = 0i64;
        tail_json_lines(&events, 2 * 1024 * 1024, |r| {
            if last_ts == 0 {
                last_ts = r.get("timestamp").and_then(parse_ts_ms).unwrap_or(0);
            }
            if last_user.is_empty() && r.get("type").and_then(Value::as_str) == Some("user.message") {
                last_user = clean_text(r["data"]["content"].as_str().unwrap_or(""));
            }
            last_ts == 0 || last_user.is_empty()
        });
        out.push(Session {
            harness: Harness::Copilot,
            id,
            launch_cwd: existing_dir(&cwd).unwrap_or_default(),
            cwd,
            title: { let n = yaml_field(&ws, "name"); if n.is_empty() { preview(&first_user) } else { preview(&n) } },
            last_user: preview(if last_user.is_empty() { &first_user } else { &last_user }),
            updated_ms: if last_ts > 0 { last_ts } else { mtime_ms(&events) },
            file: events.to_string_lossy().to_string(),
        });
    }
    out
}

pub fn transcript(file: &str) -> std::io::Result<Vec<Turn>> {
    let mut turns = Vec::new();
    for_each_json_line(Path::new(file), |r| {
        let role = match r.get("type").and_then(Value::as_str) {
            Some("user.message") => "user",
            Some("assistant.message") => "assistant",
            _ => return true,
        };
        let text = clean_text(r["data"]["content"].as_str().unwrap_or(""));
        if keep_turn(role, &text) {
            turns.push(Turn { role: role.into(), text });
        }
        true
    })?;
    Ok(turns)
}

pub fn resume_argv(s: &Session) -> Vec<String> {
    vec!["copilot".into(), format!("--resume={}", s.id)]
}

/// Delete the session folder, then best-effort remove its rows from Copilot's index DB.
pub fn delete(p: &Paths, s: &Session) -> Result<(), String> {
    let root = p.copilot.join("session-state");
    let dir = Path::new(&s.file).parent().ok_or("unknown Copilot session folder")?.to_path_buf();
    let ok = match (root.canonicalize(), dir.canonicalize()) {
        (Ok(r), Ok(d)) => d.starts_with(&r) && d != r,
        _ => false,
    };
    if !ok {
        return Err(format!("refusing to delete {}: not inside {}", dir.display(), root.display()));
    }
    std::fs::remove_dir_all(&dir).map_err(|e| format!("could not delete {}: {e}", dir.display()))?;
    if let Ok(c) = rusqlite::Connection::open(p.copilot.join("session-store.db")) {
        let _ = c.busy_timeout(std::time::Duration::from_secs(3));
        for t in ["turns", "checkpoints", "session_files", "session_refs"] {
            let _ = c.execute(&format!("DELETE FROM {t} WHERE session_id = ?1"), [&s.id]);
        }
        let _ = c.execute("DELETE FROM sessions WHERE id = ?1", [&s.id]);
    }
    Ok(())
}
