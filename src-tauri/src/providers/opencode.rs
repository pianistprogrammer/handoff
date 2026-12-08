use crate::model::*;
use crate::paths::Paths;
use crate::providers::Ctx;
use crate::util::*;
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

fn db_path(p: &Paths) -> PathBuf {
    p.opencode.join("opencode.db")
}

fn open(p: &Paths) -> Option<Connection> {
    let path = db_path(p);
    if !path.is_file() {
        return None;
    }
    let c = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let _ = c.busy_timeout(Duration::from_secs(3));
    Some(c)
}

fn has_table(c: &Connection, name: &str) -> bool {
    c.query_row(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1",
        [name],
        |_| Ok(()),
    )
    .is_ok()
}

pub fn discover(p: &Paths) -> Vec<Session> {
    let Some(c) = open(p) else { return vec![] };
    if has_table(&c, "session_v2") {
        discover_v2(&c)
    } else {
        discover_v1(&c)
    }
}

fn mk(id: String, dir: String, title: String, first: String, last: String, upd: i64) -> Session {
    let first = clean_text(&first);
    Session {
        harness: Harness::OpenCode,
        id,
        launch_cwd: existing_dir(&dir).unwrap_or_default(),
        cwd: dir,
        title: {
            let t = title.trim();
            if t.is_empty() || t.starts_with("New session - ") || t.starts_with("Child session - ") { preview(&first) } else { preview(t) }
        },
        last_user: preview(&clean_text(if last.is_empty() { &first } else { &last })),
        updated_ms: upd,
        file: String::new(),
    }
}

fn discover_v2(c: &Connection) -> Vec<Session> {
    let Ok(mut st) = c.prepare(
        "SELECT s.id, s.directory, COALESCE(s.title,''), s.time_updated,
          (SELECT json_extract(m.data,'$.text') FROM session_message m WHERE m.session_id=s.id AND m.type='user' ORDER BY m.seq LIMIT 1),
          (SELECT json_extract(m.data,'$.text') FROM session_message m WHERE m.session_id=s.id AND m.type='user' ORDER BY m.seq DESC LIMIT 1)
         FROM session_v2 s WHERE s.parent_id IS NULL AND s.time_archived IS NULL",
    ) else { return vec![] };
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, Option<String>>(5)?,
        ))
    });
    let Ok(rows) = rows else { return vec![] };
    rows.flatten()
        .filter_map(|(id, dir, title, upd, first, last)| {
            let first = first?; // no user message: nothing to continue
            Some(mk(id, dir, title, first, last.unwrap_or_default(), upd))
        })
        .collect()
}

const V1_USER_TEXT: &str = "SELECT json_extract(p.data,'$.text') FROM part p JOIN message m ON m.id=p.message_id \
 WHERE p.session_id=s.id AND json_extract(m.data,'$.role')='user' AND json_extract(p.data,'$.type')='text' \
 AND COALESCE(json_extract(p.data,'$.synthetic'),0)=0 AND COALESCE(json_extract(p.data,'$.ignored'),0)=0";

fn discover_v1(c: &Connection) -> Vec<Session> {
    let sql = format!(
        "SELECT s.id, s.directory, s.title, s.time_updated, ({V1_USER_TEXT} ORDER BY p.id LIMIT 1), ({V1_USER_TEXT} ORDER BY p.id DESC LIMIT 1) \
         FROM session s WHERE s.parent_id IS NULL AND s.time_archived IS NULL"
    );
    let Ok(mut st) = c.prepare(&sql) else { return vec![] };
    let Ok(rows) = st.query_map([], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?))
    }) else { return vec![] };
    rows.flatten()
        .filter_map(|(id, dir, title, upd, first, last): (String, String, String, i64, Option<String>, Option<String>)| {
            Some(mk(id, dir, title, first?, last.unwrap_or_default(), upd))
        })
        .collect()
}

pub fn transcript(p: &Paths, id: &str) -> Result<Vec<Turn>, String> {
    let c = open(p).ok_or("OpenCode database not found")?;
    let mut turns = Vec::new();
    if has_table(&c, "session_v2") {
        let mut st = c
            .prepare("SELECT type, data FROM session_message WHERE session_id=?1 AND type IN ('user','assistant') ORDER BY seq")
            .map_err(|e| e.to_string())?;
        let rows = st
            .query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        for (ty, data) in rows.flatten() {
            let Ok(v) = serde_json::from_str::<Value>(&data) else { continue };
            let text = if ty == "user" {
                v.get("text").and_then(Value::as_str).unwrap_or("").to_string()
            } else {
                v.get("content")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
                            .filter_map(|p| p.get("text").and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default()
            };
            let text = clean_text(&text);
            if keep_turn(&ty, &text) {
                turns.push(Turn { role: ty, text });
            }
        }
    } else {
        let mut st = c
            .prepare("SELECT json_extract(m.data,'$.role'), p.data FROM message m JOIN part p ON p.message_id=m.id WHERE m.session_id=?1 ORDER BY m.time_created, m.id, p.id")
            .map_err(|e| e.to_string())?;
        let rows = st
            .query_map([id], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        let mut cur_role = String::new();
        let mut buf: Vec<String> = Vec::new();
        let flush = |role: &str, buf: &mut Vec<String>, turns: &mut Vec<Turn>| {
            let text = clean_text(&buf.join("\n"));
            buf.clear();
            if keep_turn(role, &text) {
                turns.push(Turn { role: role.into(), text });
            }
        };
        for (role, data) in rows.flatten() {
            let role = role.unwrap_or_default();
            let Ok(v) = serde_json::from_str::<Value>(&data) else { continue };
            if role != cur_role {
                flush(&cur_role.clone(), &mut buf, &mut turns);
                cur_role = role;
            }
            if v.get("type").and_then(Value::as_str) == Some("text")
                && v.get("synthetic").and_then(Value::as_bool) != Some(true)
                && v.get("ignored").and_then(Value::as_bool) != Some(true)
            {
                if let Some(t) = v.get("text").and_then(Value::as_str) {
                    buf.push(t.to_string());
                }
            }
        }
        flush(&cur_role.clone(), &mut buf, &mut turns);
    }
    Ok(turns)
}

const ID_ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// opencode id: prefix + "_" + 12 hex (unixMillis*0x1000+1, bitwise-NOT for
/// descending ids such as sessions) + 14 random base62 chars.
fn oc_id(prefix: &str, descending: bool, at_ms: i64) -> String {
    use rand::RngCore;
    let mut v = (at_ms as u64).wrapping_mul(0x1000).wrapping_add(1);
    if descending {
        v = !v;
    }
    let mut r = [0u8; 14];
    rand::thread_rng().fill_bytes(&mut r);
    let suffix: String = r.iter().map(|b| ID_ALPHABET[*b as usize % ID_ALPHABET.len()] as char).collect();
    format!("{prefix}_{:012x}{suffix}", v & 0xFFFF_FFFF_FFFF)
}

fn major_version(ctx: &Ctx) -> Result<u32, String> {
    let (code, out, err) = run_cmd(&ctx.bin(Harness::OpenCode)?, &["--version"], None, &ctx.path_env, Duration::from_secs(20))?;
    if code != 0 {
        return Err(format!("opencode --version failed: {err}"));
    }
    out.trim()
        .trim_start_matches("opencode")
        .trim()
        .trim_start_matches('v')
        .split('.')
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("unrecognized opencode version: {}", out.trim()))
}

pub fn write(ctx: &Ctx, cwd: &str, turns: &[Turn]) -> Result<Session, String> {
    let dir = existing_dir(cwd).ok_or("OpenCode needs the session's workspace folder to exist")?;
    let bin = ctx.bin(Harness::OpenCode)?;
    let major = major_version(ctx)?;
    let now = now_ms();
    let sid = oc_id("ses", true, now);
    let (first, _) = crate::providers::user_previews(turns);
    let title = if first.is_empty() { "Continued with Handoff".to_string() } else { first.chars().take(80).collect() };
    let updated = now + turns.len() as i64;
    let mut messages = Vec::new();
    for (i, t) in turns.iter().enumerate() {
        let at = now + i as i64 + 1;
        let mid = oc_id("msg", false, at);
        if major >= 2 {
            let m = if t.role == "user" {
                json!({"id":mid,"type":"user","text":t.text,"time":{"created":at}})
            } else {
                json!({"id":mid,"type":"assistant","agent":"build",
                    "model":{"providerID":"handoff","id":"converted-transcript"},
                    "content":[{"type":"text","text":t.text}],
                    "time":{"created":at,"completed":at}})
            };
            messages.push(m);
        } else {
            let pid = oc_id("prt", false, at);
            let info = if t.role == "user" {
                json!({"id":mid,"sessionID":sid,"role":"user","time":{"created":at},"agent":"build",
                    "model":{"providerID":"handoff","modelID":"converted-transcript"}})
            } else {
                let parent = messages
                    .last()
                    .and_then(|m: &Value| m["info"]["id"].as_str())
                    .unwrap_or(&mid)
                    .to_string();
                json!({"id":mid,"sessionID":sid,"role":"assistant","time":{"created":at},"parentID":parent,
                    "modelID":"converted-transcript","providerID":"handoff","mode":"build","agent":"build",
                    "path":{"cwd":dir,"root":dir},"cost":0,
                    "tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}}})
            };
            messages.push(json!({"info":info,"parts":[{"id":pid,"sessionID":sid,"messageID":mid,"type":"text","text":t.text}]}));
        }
    }
    let info = if major >= 2 {
        json!({"id":sid,"projectID":"handoff","title":title,"location":{"directory":dir},
            "time":{"created":now,"updated":updated},"cost":0,
            "tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}}})
    } else {
        json!({"id":sid,"slug":format!("handoff-{}",random_hex(4)),"projectID":"handoff","directory":dir,
            "title":title,"version":"handoff","time":{"created":now,"updated":updated}})
    };
    let file = std::env::temp_dir().join(format!("handoff-opencode-{}.json", random_hex(6)));
    std::fs::write(&file, json!({"info":info,"messages":messages}).to_string()).map_err(|e| e.to_string())?;
    let f = file.to_string_lossy().to_string();
    let args: Vec<&str> = if major >= 2 { vec!["session", "import", &f] } else { vec!["import", &f] };
    let res = run_cmd(&bin, &args, Some(&dir), &ctx.path_env, Duration::from_secs(90));
    let _ = std::fs::remove_file(&file);
    let (code, out, err) = res?;
    if code != 0 || !out.contains(&format!("Imported session: {sid}")) {
        return Err(format!("opencode import failed: {} {}", out.trim(), err.trim()));
    }
    Ok(crate::providers::summarize(Harness::OpenCode, sid, &dir, turns, now, String::new()))
}

pub fn resume_argv(s: &Session) -> Vec<String> {
    vec!["opencode".into(), "--session".into(), s.id.clone()]
}
