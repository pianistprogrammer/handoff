use crate::model::*;
use crate::paths::Paths;
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub fn discover(p: &Paths) -> Vec<PathBuf> {
    jsonl_files(&p.claude.join("projects"))
        .into_iter()
        .filter(|f| !f.components().any(|c| c.as_os_str() == "subagents"))
        .collect()
}

fn user_text(rec: &Value) -> String {
    if rec.get("type").and_then(Value::as_str) != Some("user") {
        return String::new();
    }
    if rec.get("isMeta").and_then(Value::as_bool) == Some(true) {
        return String::new();
    }
    let Some(m) = rec.get("message") else { return String::new() };
    if m.get("role").and_then(Value::as_str) != Some("user") {
        return String::new();
    }
    let t = clean_text(&text_from_content(&m["content"]));
    if useful_user_text(&t) {
        t
    } else {
        String::new()
    }
}

pub fn parse(path: &Path) -> Option<Session> {
    let project_dir = path.parent()?.file_name()?.to_string_lossy().to_string();
    let mut id = path.file_stem()?.to_string_lossy().to_string();
    let mut launch = String::new();
    let mut first_existing = String::new();
    let mut first_user = String::new();
    let mut any_cwd = String::new();
    let mut n = 0;
    for_each_json_line(path, |r| {
        n += 1;
        if let Some(s) = r.get("sessionId").and_then(Value::as_str) {
            if !s.is_empty() {
                id = s.to_string();
            }
        }
        if let Some(c) = r.get("cwd").and_then(Value::as_str) {
            if !c.is_empty() {
                if any_cwd.is_empty() {
                    any_cwd = c.to_string();
                }
                if first_existing.is_empty() {
                    first_existing = existing_dir(c).unwrap_or_default();
                }
                if launch.is_empty() && claude_project_dir(c) == project_dir {
                    launch = c.to_string();
                }
            }
        }
        if first_user.is_empty() {
            first_user = user_text(r);
        }
        !(!launch.is_empty() && !first_user.is_empty()) && n < 4000
    })
    .ok()?;
    if first_user.is_empty() {
        return None; // nothing the human typed: not worth listing
    }
    let mut last_user = String::new();
    let mut last_ts = 0i64;
    let mut tail_cwd = String::new();
    let mut ai_title = String::new();
    tail_json_lines(path, 2 * 1024 * 1024, |r| {
        if ai_title.is_empty() && r.get("type").and_then(Value::as_str) == Some("ai-title") {
            ai_title = r.get("aiTitle").and_then(Value::as_str).unwrap_or("").trim().to_string();
        }
        if last_ts == 0 {
            last_ts = r.get("timestamp").and_then(parse_ts_ms).unwrap_or(0);
        }
        if tail_cwd.is_empty() {
            tail_cwd = r.get("cwd").and_then(Value::as_str).unwrap_or("").to_string();
        }
        if last_user.is_empty() {
            last_user = user_text(r);
        }
        last_ts == 0 || tail_cwd.is_empty() || last_user.is_empty() || ai_title.is_empty()
    });
    let cwd = if !tail_cwd.is_empty() { tail_cwd } else { any_cwd };
    if launch.is_empty() {
        launch = existing_dir(&cwd).unwrap_or(first_existing);
    }
    Some(Session {
        harness: Harness::Claude,
        id,
        cwd,
        launch_cwd: launch,
        title: if ai_title.is_empty() { preview(&first_user) } else { preview(&ai_title) },
        last_user: preview(if last_user.is_empty() { &first_user } else { &last_user }),
        updated_ms: if last_ts > 0 { last_ts } else { mtime_ms(path) },
        file: path.to_string_lossy().to_string(),
    })
}

pub fn transcript(file: &str) -> std::io::Result<Vec<Turn>> {
    let mut turns = Vec::new();
    for_each_json_line(Path::new(file), |r| {
        if r.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            return true;
        }
        let Some(m) = r.get("message") else { return true };
        let role = m.get("role").and_then(Value::as_str).unwrap_or("");
        let text = clean_text(&text_from_content(&m["content"]));
        if keep_turn(role, &text) {
            turns.push(Turn { role: role.into(), text });
        }
        true
    })?;
    Ok(turns)
}

pub fn write(p: &Paths, cwd: &str, turns: &[Turn]) -> Result<Session, String> {
    let id = new_uuid();
    let now = now_ms();
    let path = p
        .claude
        .join("projects")
        .join(claude_project_dir(cwd))
        .join(format!("{id}.jsonl"));
    let mut out = String::new();
    let mut push = |v: Value| {
        out.push_str(&v.to_string());
        out.push('\n');
    };
    push(json!({"type":"permission-mode","permissionMode":"default","sessionId":id}));
    let mut parent = Value::Null;
    for (i, t) in turns.iter().enumerate() {
        let uuid = new_uuid();
        let mut rec = json!({
            "parentUuid": parent, "isSidechain": false, "type": t.role, "uuid": uuid,
            "timestamp": rfc3339(now + i as i64 + 1), "userType": "external",
            "entrypoint": "cli", "cwd": cwd, "sessionId": id, "version": "handoff",
        });
        if t.role == "user" {
            rec["message"] = json!({"role":"user","content":t.text});
            rec["permissionMode"] = json!("default");
        } else {
            let flat = uuid.replace('-', "");
            rec["requestId"] = json!(format!("req_{flat}"));
            rec["message"] = json!({
                "id": format!("msg_{flat}"), "type":"message", "role":"assistant",
                "model":"<synthetic>", "content":[{"type":"text","text":t.text}],
                "stop_reason":"end_turn", "stop_sequence": null, "usage": {}
            });
        }
        push(rec);
        parent = json!(uuid);
    }
    write_atomic(&path, &out).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(crate::providers::summarize(Harness::Claude, id, cwd, turns, now, path.to_string_lossy().to_string()))
}

pub fn resume_argv(s: &Session) -> Vec<String> {
    vec!["claude".into(), "--resume".into(), s.id.clone()]
}
