//! VS Code (and Insiders) Copilot Chat sessions.
//!
//! Each chat is `<User>/workspaceStorage/<hash>/chatSessions/<id>.jsonl` (or under
//! `globalStorage/emptyWindowChatSessions`): an append-only patch log.
//!   {"kind":0,"v":{...}}                      full snapshot
//!   {"kind":1,"k":[path...],"v":value}        set value at path
//!   {"kind":2,"k":[path...],"v":[...],"i":N}  truncate array to N (if given), then append v
//! Files can be hundreds of MB (tool output), so listing reads only the head, and
//! transcripts skip every patch that isn't about a request's message or response.
use crate::model::*;
use crate::paths::Paths;
use crate::util::*;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

pub fn user_dirs(p: &Paths) -> Vec<PathBuf> {
    ["Code", "Code - Insiders"]
        .iter()
        .map(|n| p.vscode.join(n).join("User"))
        .filter(|d| d.is_dir())
        .collect()
}

fn jsonl_in(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().map(|x| x == "jsonl").unwrap_or(false) {
            out.push(p);
        }
    }
}

pub fn discover(p: &Paths) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for u in user_dirs(p) {
        if let Ok(rd) = std::fs::read_dir(u.join("workspaceStorage")) {
            for ws in rd.flatten() {
                jsonl_in(&ws.path().join("chatSessions"), &mut out);
            }
        }
        jsonl_in(&u.join("globalStorage").join("emptyWindowChatSessions"), &mut out);
    }
    out
}

/// "Visual Studio Code" or "... - Insiders", from the storage path.
pub fn app_name(file: &str) -> &'static str {
    if file.contains("/Code - Insiders/") {
        "Visual Studio Code - Insiders"
    } else {
        "Visual Studio Code"
    }
}

pub fn app_path() -> Option<PathBuf> {
    let h = home_dir();
    ["Visual Studio Code.app", "Visual Studio Code - Insiders.app"].iter().find_map(|a| {
        [Path::new("/Applications").join(a), h.join("Applications").join(a)].into_iter().find(|p| p.exists())
    })
}

pub fn app_installed() -> bool {
    let h = home_dir();
    ["Visual Studio Code.app", "Visual Studio Code - Insiders.app"]
        .iter()
        .any(|a| Path::new("/Applications").join(a).exists() || h.join("Applications").join(a).exists())
}

fn file_url_to_path(u: &str) -> String {
    u.strip_prefix("file://").map(percent_decode).unwrap_or_default()
}

/// Workspace folder for a chat file, from the sibling workspace.json.
fn workspace_folder(file: &Path) -> String {
    let ws = file.parent().and_then(Path::parent).map(|d| d.join("workspace.json"));
    let Some(Ok(text)) = ws.map(std::fs::read_to_string) else { return String::new() };
    let Ok(v) = serde_json::from_str::<Value>(&text) else { return String::new() };
    if let Some(f) = v.get("folder").and_then(Value::as_str) {
        return file_url_to_path(f);
    }
    if let Some(w) = v.get("workspace").and_then(Value::as_str) {
        let p = file_url_to_path(w);
        return Path::new(&p).parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
    }
    String::new()
}

fn first_text(requests: &Value) -> String {
    requests
        .get(0)
        .and_then(|r| r.get("message"))
        .and_then(|m| m.get("text"))
        .and_then(Value::as_str)
        .map(|s| clean_text(s))
        .unwrap_or_default()
}

pub fn parse(path: &Path) -> Option<Session> {
    let mut r = BufReader::with_capacity(256 * 1024, File::open(path).ok()?);
    let (mut title, mut first) = (String::new(), String::new());
    let mut buf = Vec::new();
    let mut n = 0;
    loop {
        buf.clear();
        if r.read_until(b'\n', &mut buf).ok()? == 0 {
            break;
        }
        n += 1;
        if n > 400 {
            break;
        }
        let line = String::from_utf8_lossy(&buf);
        let t = line.trim();
        let hp = head_path(t);
        let (kind, path) = hp.as_ref().map(|(k, p)| (*k, p.as_slice())).unwrap_or((9, &[]));
        if kind == 0 {
            if let Ok(v) = serde_json::from_str::<Value>(t) {
                let v = &v["v"];
                if let Some(s) = v.get("customTitle").and_then(Value::as_str) {
                    title = s.trim().to_string();
                }
                if first.is_empty() {
                    first = first_text(&v["requests"]);
                }
            }
        } else if kind == 1 && path == ["customTitle"] {
            if let Ok(v) = serde_json::from_str::<Value>(t) {
                title = v["v"].as_str().unwrap_or("").trim().to_string();
            }
        } else if kind == 2 && path == ["requests"] && first.is_empty() {
            if let Ok(v) = serde_json::from_str::<Value>(t) {
                first = first_text(&v["v"]);
            }
        }
        if !first.is_empty() && (!title.is_empty() || n >= 60) {
            break;
        }
    }
    if first.is_empty() {
        return None; // empty chat: nothing to continue
    }
    let cwd = workspace_folder(path);
    Some(Session {
        harness: Harness::VsCode,
        id: path.file_stem()?.to_string_lossy().to_string(),
        launch_cwd: existing_dir(&cwd).unwrap_or_default(),
        cwd,
        title: if title.is_empty() { preview(&first) } else { preview(&title) },
        last_user: preview(&first),
        updated_ms: mtime_ms(path),
        file: path.to_string_lossy().to_string(),
    })
}

// ---------- transcript ----------

fn inline_name(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        return basename(s);
    }
    for key in ["name", "path", "fsPath"] {
        if let Some(s) = v.get(key).and_then(Value::as_str) {
            return basename(s);
        }
    }
    if let Some(s) = v.get("uri").and_then(|u| u.get("path")).and_then(Value::as_str) {
        return basename(s);
    }
    "file".into()
}

/// Keep only what a transcript needs from a response part.
fn reduce_part(p: &Value) -> Value {
    match p.get("kind").and_then(Value::as_str) {
        None => match p.get("value").and_then(Value::as_str) {
            Some(v) => json!({ "value": v }),
            None => json!({ "kind": "other" }),
        },
        Some("inlineReference") => json!({ "kind": "ref", "text": inline_name(&p["inlineReference"]) }),
        Some("toolInvocationSerialized") => json!({ "kind": "tool" }),
        Some(_) => json!({ "kind": "other" }),
    }
}

fn reduce_parts(v: &Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(reduce_part).collect()),
        other => reduce_part(other),
    }
}

fn reduce_request(q: &Value) -> Value {
    let text = q.get("message").and_then(|m| m.get("text")).cloned().unwrap_or(Value::Null);
    let resp = q.get("response").map(reduce_parts).unwrap_or_else(|| json!([]));
    json!({ "message": { "text": text }, "response": resp })
}

/// ("requests", 3, "response") style path from a patch line's first bytes, without parsing the line.
fn head_path(line: &str) -> Option<(u8, Vec<String>)> {
    let head = &line.as_bytes()[..line.len().min(240)];
    let head = std::str::from_utf8(head).unwrap_or_else(|e| std::str::from_utf8(&head[..e.valid_up_to()]).unwrap_or(""));
    // Order-independent: real files put "kind" first, but don't rely on it.
    let at = head.find("\"kind\":")? + 7;
    let kind = head.as_bytes().get(at).filter(|c| c.is_ascii_digit()).map(|c| c - b'0')?;
    let path = match head.find("\"k\":[") {
        Some(i) => {
            let rest = &head[i + 5..];
            let inner = &rest[..rest.find(']')?];
            inner.split(',').map(|s| s.trim().trim_matches('"').to_string()).filter(|s| !s.is_empty()).collect()
        }
        None => Vec::new(),
    };
    Some((kind, path))
}

fn step<'a>(cur: &'a mut Value, key: &str) -> Option<&'a mut Value> {
    match cur {
        Value::Array(a) => key.parse::<usize>().ok().and_then(move |i| a.get_mut(i)),
        Value::Object(o) => o.get_mut(key),
        _ => None,
    }
}

fn apply(doc: &mut Value, kind: u8, path: &[String], line: &Value) {
    let mut cur = doc;
    let (last, prefix) = match path.split_last() {
        Some(x) => x,
        None => return,
    };
    for p in prefix {
        match step(cur, p) {
            Some(n) => cur = n,
            None => return,
        }
    }
    match kind {
        1 => {
            let v = line.get("v").cloned().unwrap_or(Value::Null);
            match cur {
                Value::Array(a) => {
                    if let Ok(i) = last.parse::<usize>() {
                        if i < a.len() {
                            a[i] = v;
                        } else if i == a.len() {
                            a.push(v);
                        }
                    }
                }
                Value::Object(o) => {
                    o.insert(last.clone(), v);
                }
                _ => {}
            }
        }
        2 => {
            let Some(target) = step(cur, last) else { return };
            let Value::Array(arr) = target else { return };
            if let Some(i) = line.get("i").and_then(Value::as_u64) {
                arr.truncate(i as usize);
            }
            if let Some(Value::Array(items)) = line.get("v") {
                arr.extend(items.iter().cloned());
            }
        }
        _ => {}
    }
}

pub fn transcript(file: &str) -> std::io::Result<Vec<Turn>> {
    let mut r = BufReader::with_capacity(512 * 1024, File::open(file)?);
    let mut doc = json!({ "requests": [] });
    let mut buf = Vec::new();
    loop {
        buf.clear();
        if r.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        let line = String::from_utf8_lossy(&buf);
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let Some((kind, path)) = head_path(t) else { continue };
        if kind == 0 {
            if let Ok(mut v) = serde_json::from_str::<Value>(t) {
                let reqs: Vec<Value> = v["v"]["requests"].as_array().map(|a| a.iter().map(reduce_request).collect()).unwrap_or_default();
                doc = json!({ "requests": reqs });
                let _ = v.take();
            }
            continue;
        }
        if path.first().map(String::as_str) != Some("requests") {
            continue;
        }
        let wanted = path.len() == 1 || matches!(path.get(2).map(String::as_str), Some("response") | Some("message"));
        if !wanted {
            continue; // result / metadata / timings etc: skipped unparsed
        }
        let Ok(mut v) = serde_json::from_str::<Value>(t) else { continue };
        let reduced = match (path.len(), path.get(2).map(String::as_str)) {
            (1, _) => v.get("v").map(|x| Value::Array(x.as_array().map(|a| a.iter().map(reduce_request).collect()).unwrap_or_default())),
            (_, Some("response")) => v.get("v").map(reduce_parts),
            (3, Some("message")) => v.get("v").map(|m| json!({ "text": m.get("text").cloned().unwrap_or(Value::Null) })),
            _ => v.get("v").cloned(),
        };
        if let Some(r) = reduced {
            v["v"] = r;
        }
        apply(&mut doc, kind, &path, &v);
    }

    let mut turns = Vec::new();
    for q in doc["requests"].as_array().cloned().unwrap_or_default() {
        let user = clean_text(q["message"]["text"].as_str().unwrap_or(""));
        if keep_turn("user", &user) {
            turns.push(Turn { role: "user".into(), text: user });
        }
        let mut text = String::new();
        for part in q["response"].as_array().cloned().unwrap_or_default() {
            match part.get("kind").and_then(Value::as_str) {
                None => text.push_str(part["value"].as_str().unwrap_or("")),
                Some("ref") => {
                    text.push('`');
                    text.push_str(part["text"].as_str().unwrap_or("file"));
                    text.push('`');
                }
                Some("tool") => {
                    if !text.is_empty() && !text.ends_with("\n\n") {
                        text.push_str("\n\n");
                    }
                }
                _ => {}
            }
        }
        let text = clean_text(&text);
        if keep_turn("assistant", &text) {
            turns.push(Turn { role: "assistant".into(), text });
        }
    }
    Ok(turns)
}
