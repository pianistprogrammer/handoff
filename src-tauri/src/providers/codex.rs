use crate::model::*;
use crate::paths::Paths;
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub fn discover(p: &Paths) -> Vec<PathBuf> {
    jsonl_files(&p.codex.join("sessions"))
}

/// (role, text) for a response_item message payload.
fn message(payload: &Value) -> (String, String) {
    if payload.get("type").and_then(Value::as_str) != Some("message") {
        return (String::new(), String::new());
    }
    let role = payload.get("role").and_then(Value::as_str).unwrap_or("").to_string();
    (role, clean_text(&text_from_content(&payload["content"])))
}

fn is_subagent(meta: &Value) -> bool {
    meta.get("parent_thread_id").and_then(Value::as_str).map(|s| !s.is_empty()).unwrap_or(false)
        || meta.get("thread_source").and_then(Value::as_str) == Some("subagent")
        || meta.get("source").and_then(|s| s.get("subagent")).is_some()
}

pub fn parse(path: &Path) -> Option<Session> {
    let mut id = uuid_in(&path.file_name()?.to_string_lossy()).unwrap_or_default();
    let mut cwd = String::new();
    let mut first_user = String::new();
    let mut meta_seen = false;
    let mut sub = false;
    let mut n = 0;
    for_each_json_line(path, |r| {
        n += 1;
        match r.get("type").and_then(Value::as_str) {
            Some("session_meta") => {
                let m = &r["payload"];
                if is_subagent(m) {
                    sub = true;
                    return false;
                }
                meta_seen = true;
                if let Some(s) = m.get("id").and_then(Value::as_str) {
                    id = s.to_string();
                }
                if let Some(s) = m.get("cwd").and_then(Value::as_str) {
                    cwd = s.to_string();
                }
            }
            Some("response_item") if first_user.is_empty() => {
                let (role, text) = message(&r["payload"]);
                if role == "user" && useful_user_text(&text) {
                    first_user = text;
                }
            }
            _ => {}
        }
        !(meta_seen && !first_user.is_empty()) && n < 4000
    })
    .ok()?;
    if sub || id.is_empty() || first_user.is_empty() {
        return None;
    }
    let mut last_user = String::new();
    let mut last_ts = 0i64;
    let mut tail_cwd = String::new();
    tail_json_lines(path, 2 * 1024 * 1024, |r| {
        if last_ts == 0 {
            last_ts = r.get("timestamp").and_then(parse_ts_ms).unwrap_or(0);
        }
        match r.get("type").and_then(Value::as_str) {
            Some("turn_context") if tail_cwd.is_empty() => {
                tail_cwd = r["payload"].get("cwd").and_then(Value::as_str).unwrap_or("").trim().to_string();
            }
            Some("response_item") if last_user.is_empty() => {
                let (role, text) = message(&r["payload"]);
                if role == "user" && useful_user_text(&text) {
                    last_user = text;
                }
            }
            _ => {}
        }
        last_ts == 0 || tail_cwd.is_empty() || last_user.is_empty()
    });
    if !tail_cwd.is_empty() {
        cwd = tail_cwd;
    }
    Some(Session {
        harness: Harness::Codex,
        id,
        launch_cwd: existing_dir(&cwd).unwrap_or_default(),
        cwd,
        title: preview(&first_user),
        last_user: preview(if last_user.is_empty() { &first_user } else { &last_user }),
        updated_ms: if last_ts > 0 { last_ts } else { mtime_ms(path) },
        file: path.to_string_lossy().to_string(),
    })
}

pub fn transcript(file: &str) -> std::io::Result<Vec<Turn>> {
    let mut turns = Vec::new();
    for_each_json_line(Path::new(file), |r| {
        if r.get("type").and_then(Value::as_str) != Some("response_item") {
            return true;
        }
        let (role, text) = message(&r["payload"]);
        if keep_turn(&role, &text) {
            turns.push(Turn { role, text });
        }
        true
    })?;
    Ok(turns)
}

pub fn write(p: &Paths, cwd: &str, turns: &[Turn]) -> Result<Session, String> {
    let id = new_uuid();
    let now = now_ms();
    let local = chrono::Local::now();
    let path = p
        .codex
        .join("sessions")
        .join(local.format("%Y").to_string())
        .join(local.format("%m").to_string())
        .join(local.format("%d").to_string())
        .join(format!("rollout-{}-{id}.jsonl", local.format("%Y-%m-%dT%H-%M-%S")));
    let mut out = String::new();
    let mut push = |v: Value| {
        out.push_str(&v.to_string());
        out.push('\n');
    };
    push(json!({
        "timestamp": rfc3339(now), "type": "session_meta",
        "payload": {"id": id, "timestamp": rfc3339(now), "cwd": cwd, "originator": "handoff",
                    "cli_version": "handoff", "source": "cli", "thread_source": "user",
                    "model_provider": "openai"}
    }));
    for (i, t) in turns.iter().enumerate() {
        let ts = rfc3339(now + i as i64 + 1);
        let ct = if t.role == "user" { "input_text" } else { "output_text" };
        push(json!({"timestamp": ts, "type": "response_item",
            "payload": {"type":"message","role":t.role,"content":[{"type":ct,"text":t.text}]}}));
        let ev = if t.role == "user" { "user_message" } else { "agent_message" };
        push(json!({"timestamp": ts, "type": "event_msg", "payload": {"type": ev, "message": t.text}}));
    }
    write_atomic(&path, &out).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(crate::providers::summarize(Harness::Codex, id, cwd, turns, now, path.to_string_lossy().to_string()))
}

pub fn resume_argv(s: &Session) -> Vec<String> {
    vec!["codex".into(), "resume".into(), s.id.clone()]
}

/// id -> thread name from ~/.codex/session_index.jsonl (latest entry wins).
pub fn thread_names(p: &Paths) -> std::collections::HashMap<String, String> {
    let mut m = std::collections::HashMap::new();
    let _ = for_each_json_line(&p.codex.join("session_index.jsonl"), |r| {
        if let (Some(id), Some(n)) = (r.get("id").and_then(Value::as_str), r.get("thread_name").and_then(Value::as_str)) {
            if !n.trim().is_empty() {
                m.insert(id.to_string(), n.trim().to_string());
            }
        }
        true
    });
    m
}
