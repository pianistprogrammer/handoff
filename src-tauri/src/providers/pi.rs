use crate::model::*;
use crate::paths::Paths;
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(crate) fn session_root(p: &Paths) -> PathBuf {
    if let Some(v) = std::env::var_os("PI_CODING_AGENT_SESSION_DIR") {
        return PathBuf::from(v);
    }
    if let Ok(s) = std::fs::read_to_string(p.pi.join("settings.json")) {
        if let Ok(v) = serde_json::from_str::<Value>(&s) {
            if let Some(d) = v.get("sessionDir").and_then(Value::as_str) {
                let d = d.trim();
                if let Some(rest) = d.strip_prefix("~/") {
                    return home_dir().join(rest);
                }
                if !d.is_empty() {
                    return PathBuf::from(d);
                }
            }
        }
    }
    p.pi.join("sessions")
}

fn session_dir_for(p: &Paths, cwd: &str) -> PathBuf {
    let root = session_root(p);
    let custom = std::env::var_os("PI_CODING_AGENT_SESSION_DIR").is_some()
        || std::fs::read_to_string(p.pi.join("settings.json"))
            .map(|s| s.contains("\"sessionDir\""))
            .unwrap_or(false);
    if custom {
        return root;
    }
    let safe = cwd
        .trim_start_matches(['/', '\\'])
        .replace(['/', '\\', ':'], "-");
    root.join(format!("--{safe}--"))
}

pub fn discover(p: &Paths) -> Vec<PathBuf> {
    jsonl_files(&session_root(p))
}

fn msg_text(r: &Value) -> (String, String) {
    let m = &r["message"];
    let role = m.get("role").and_then(Value::as_str).unwrap_or("").to_string();
    (role, clean_text(&text_from_content(&m["content"])))
}

pub fn parse(path: &Path) -> Option<Session> {
    let mut id = String::new();
    let mut cwd = String::new();
    let mut first_user = String::new();
    let mut header = false;
    let mut n = 0;
    for_each_json_line(path, |r| {
        n += 1;
        if !header {
            header = true;
            if r.get("type").and_then(Value::as_str) != Some("session") {
                id.clear();
                return false;
            }
            // Sub-agent runs carry a parentSession link; they are not conversations.
            if r.get("parentSession").and_then(Value::as_str).map(|s| !s.is_empty()).unwrap_or(false) {
                id.clear();
                return false;
            }
            id = r.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            cwd = r.get("cwd").and_then(Value::as_str).unwrap_or("").trim().to_string();
            return true;
        }
        if r.get("type").and_then(Value::as_str) == Some("message") && first_user.is_empty() {
            let (role, text) = msg_text(r);
            if role == "user" && keep_turn(&role, &text) {
                first_user = text;
            }
        }
        first_user.is_empty() && n < 4000
    })
    .ok()?;
    if id.is_empty() || first_user.is_empty() {
        return None;
    }
    let mut last_user = String::new();
    let mut last_ts = 0i64;
    let mut name = String::new();
    tail_json_lines(path, 1024 * 1024, |r| {
        if name.is_empty() && r.get("type").and_then(Value::as_str) == Some("session_info") {
            let n = r.get("name").and_then(Value::as_str).unwrap_or("").trim();
            if !n.is_empty() && n != "New thread" {
                name = n.to_string();
            }
        }
        if last_ts == 0 {
            last_ts = r.get("timestamp").and_then(parse_ts_ms).unwrap_or(0);
        }
        if last_user.is_empty() && r.get("type").and_then(Value::as_str) == Some("message") {
            let (role, text) = msg_text(r);
            if role == "user" && keep_turn(&role, &text) {
                last_user = text;
            }
        }
        last_ts == 0 || last_user.is_empty() || name.is_empty()
    });
    Some(Session {
        harness: Harness::Pi,
        id,
        launch_cwd: existing_dir(&cwd).unwrap_or_default(),
        cwd,
        title: if name.is_empty() { preview(&first_user) } else { preview(&name) },
        last_user: preview(if last_user.is_empty() { &first_user } else { &last_user }),
        updated_ms: if last_ts > 0 { last_ts } else { mtime_ms(path) },
        file: path.to_string_lossy().to_string(),
    })
}

/// Pi sessions are trees; the last entry is the active leaf. Follow parentId
/// links from it so abandoned branches aren't transferred.
pub fn transcript(file: &str) -> std::io::Result<Vec<Turn>> {
    let mut entries: HashMap<String, Value> = HashMap::new();
    let mut leaf = String::new();
    let mut version = 3;
    let mut order: Vec<Value> = Vec::new();
    let mut header = false;
    for_each_json_line(Path::new(file), |r| {
        if !header {
            header = true;
            version = r.get("version").and_then(Value::as_i64).unwrap_or(1);
            return true;
        }
        if let Some(id) = r.get("id").and_then(Value::as_str) {
            leaf = id.to_string();
            entries.insert(id.to_string(), r.clone());
        }
        order.push(r.clone());
        true
    })?;
    let path_entries: Vec<Value> = if version < 2 {
        order
    } else {
        let mut chain = Vec::new();
        let mut cur = leaf;
        let mut seen = std::collections::HashSet::new();
        while !cur.is_empty() && seen.insert(cur.clone()) {
            let Some(e) = entries.get(&cur) else { break };
            chain.push(e.clone());
            cur = e.get("parentId").and_then(Value::as_str).unwrap_or("").to_string();
        }
        chain.reverse();
        chain
    };
    let mut turns = Vec::new();
    for e in path_entries {
        if e.get("type").and_then(Value::as_str) != Some("message") {
            continue;
        }
        let (role, text) = msg_text(&e);
        if keep_turn(&role, &text) {
            turns.push(Turn { role, text });
        }
    }
    Ok(turns)
}

pub fn write(p: &Paths, cwd: &str, turns: &[Turn]) -> Result<Session, String> {
    let cwd = cwd.trim();
    if cwd.is_empty() || cwd.starts_with('(') {
        return Err("Pi needs a known workspace directory for the session".into());
    }
    let id = new_uuid();
    let now = now_ms();
    let stamp = rfc3339(now).replace([':', '.'], "-");
    let path = session_dir_for(p, cwd).join(format!("{stamp}_{id}.jsonl"));
    let mut out = String::new();
    let mut push = |v: Value| {
        out.push_str(&v.to_string());
        out.push('\n');
    };
    push(json!({"type":"session","version":3,"id":id,"timestamp":rfc3339(now),"cwd":cwd}));
    let mut parent = Value::Null;
    for (i, t) in turns.iter().enumerate() {
        let eid = random_hex(4);
        let at = now + i as i64 + 1;
        let mut m = json!({"role": t.role, "content": t.text, "timestamp": at});
        if t.role == "assistant" {
            m["content"] = json!([{"type":"text","text":t.text}]);
            m["api"] = json!("openai-completions");
            m["provider"] = json!("handoff");
            m["model"] = json!("converted-session");
            m["usage"] = json!({"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"totalTokens":0,
                "cost":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"total":0}});
            m["stopReason"] = json!("stop");
        }
        push(json!({"type":"message","id":eid,"parentId":parent,"timestamp":rfc3339(at),"message":m}));
        parent = json!(eid);
    }
    write_atomic(&path, &out).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(crate::providers::summarize(Harness::Pi, id, cwd, turns, now, path.to_string_lossy().to_string()))
}

pub fn resume_argv(s: &Session) -> Vec<String> {
    let sel = if s.file.is_empty() { s.id.clone() } else { s.file.clone() };
    vec!["pi".into(), "--session".into(), sel]
}
