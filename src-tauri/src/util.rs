use rand::RngCore;
use serde_json::Value;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub fn new_uuid() -> String {
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

pub fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

/// Claude's `content` is a string or an array of blocks; Codex/Pi use arrays
/// of {text|input_text|output_text}. Tool results are ignored.
pub fn text_from_content(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(items) => {
            let mut parts = Vec::new();
            for it in items {
                if let Some(s) = it.as_str() {
                    parts.push(s.to_string());
                    continue;
                }
                let Some(o) = it.as_object() else { continue };
                if o.get("type").and_then(Value::as_str) == Some("tool_result") {
                    continue;
                }
                for k in ["text", "input_text", "output_text"] {
                    if let Some(s) = o.get(k).and_then(Value::as_str) {
                        parts.push(s.to_string());
                        break;
                    }
                }
            }
            parts.join("\n")
        }
        _ => String::new(),
    }
}

/// Strip ANSI escapes and control characters (keeping \n and \t) and bidi
/// overrides, then trim.
pub fn clean_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // CSI / OSC sequences
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for n in chars.by_ref() {
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(n) = chars.next() {
                        if n == '\u{7}' {
                            break;
                        }
                        if n == '\u{1b}' {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let bidi = ('\u{202a}'..='\u{202e}').contains(&c) || ('\u{2066}'..='\u{2069}').contains(&c);
        if bidi || (c.is_control() && c != '\n' && c != '\t') {
            continue;
        }
        out.push(c);
    }
    out.trim().to_string()
}

/// Injected harness context that is not something the human typed.
pub fn useful_user_text(v: &str) -> bool {
    if v.is_empty() {
        return false;
    }
    const SKIP: [&str; 11] = [
        "# AGENTS.md instructions",
        "<environment_context>",
        "<permissions instructions>",
        "<collaboration_mode>",
        "<apps_instructions>",
        "<skills_instructions>",
        "<system-reminder>",
        "<local-command-caveat>",
        "<local-command-",
        "<command-name>",
        "<turn_aborted>",
    ];
    if SKIP.iter().any(|p| v.starts_with(p)) {
        return false;
    }
    if v.starts_with("# ") {
        let head: String = v.chars().take(1000).collect();
        for m in ["<INSTRUCTIONS>", "<filesystem>", "========= MEMORY_SUMMARY BEGINS ========="] {
            if head.contains(m) {
                return false;
            }
        }
    }
    true
}

pub fn keep_turn(role: &str, text: &str) -> bool {
    if role != "user" && role != "assistant" {
        return false;
    }
    if role == "user" && !useful_user_text(text) {
        return false;
    }
    !text.trim().is_empty()
}

/// Single-line preview.
pub fn preview(s: &str) -> String {
    let collapsed: Vec<&str> = s.split_whitespace().collect();
    let line = collapsed.join(" ");
    let mut out: String = line.chars().take(220).collect();
    if line.chars().count() > 220 {
        out.push('…');
    }
    out
}

pub fn parse_ts_ms(v: &Value) -> Option<i64> {
    match v {
        Value::String(s) => chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.timestamp_millis()),
        Value::Number(n) => n.as_i64(),
        _ => None,
    }
}

pub fn mtime_ms(p: &Path) -> i64 {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn rfc3339(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

/// Recursively collect *.jsonl files under root.
pub fn jsonl_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                stack.push(p);
            } else if p.extension().map(|x| x == "jsonl").unwrap_or(false) {
                out.push(p);
            }
        }
    }
    out
}

/// Stream every non-empty line parsed as JSON. Lines that fail to parse are
/// skipped. `f` returns false to stop early.
pub fn for_each_json_line(path: &Path, mut f: impl FnMut(&Value) -> bool) -> std::io::Result<()> {
    let file = File::open(path)?;
    let mut r = BufReader::with_capacity(256 * 1024, file);
    let mut buf = String::new();
    loop {
        buf.clear();
        // read_line fails on invalid utf-8; fall back to lossy bytes.
        let mut bytes = Vec::new();
        let n = r.read_until(b'\n', &mut bytes)?;
        if n == 0 {
            break;
        }
        buf.push_str(&String::from_utf8_lossy(&bytes));
        let t = buf.trim();
        if t.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(t) {
            if !f(&v) {
                break;
            }
        }
    }
    Ok(())
}

/// JSON lines from the tail of a file, newest first, reading at most
/// `max_bytes` from the end (a partial first line is dropped).
pub fn tail_json_lines(path: &Path, max_bytes: u64, mut f: impl FnMut(&Value) -> bool) {
    let Ok(mut file) = File::open(path) else { return };
    let Ok(len) = file.metadata().map(|m| m.len()) else { return };
    let start = len.saturating_sub(max_bytes);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return;
    }
    let mut data = Vec::new();
    if file.read_to_end(&mut data).is_err() {
        return;
    }
    let text = String::from_utf8_lossy(&data);
    let mut lines: Vec<&str> = text.split('\n').collect();
    if start > 0 && !lines.is_empty() {
        lines.remove(0);
    }
    for line in lines.iter().rev() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(t) {
            if !f(&v) {
                return;
            }
        }
    }
}

pub fn uuid_in(s: &str) -> Option<String> {
    let b = s.as_bytes();
    if b.len() < 36 {
        return None;
    }
    for i in 0..=b.len() - 36 {
        let w = &s[i..i + 36];
        if !w.is_char_boundary(0) {
            continue;
        }
        let ok = w.chars().enumerate().all(|(k, c)| match k {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        });
        if ok {
            return Some(w.to_string());
        }
    }
    None
}

pub fn existing_dir(p: &str) -> Option<String> {
    let p = p.trim();
    if p.is_empty() || p.starts_with('(') {
        return None;
    }
    std::fs::metadata(p).ok().filter(|m| m.is_dir()).map(|_| p.to_string())
}

/// Write path atomically: temp file in the same directory, fsync, rename.
pub fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".handoff-{}.tmp", random_hex(6)));
    {
        let mut f = File::create(&tmp)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

/// Claude names project dirs by replacing every non-[a-zA-Z0-9] char with '-'.
pub fn claude_project_dir(cwd: &str) -> String {
    let clean = cwd.trim();
    if clean.is_empty() || clean.starts_with('(') {
        return "-unknown-cwd".into();
    }
    let v: String = clean
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    if v.trim_matches('-').is_empty() {
        "-unknown-cwd".into()
    } else {
        v
    }
}

pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Run a command with a timeout. Output goes through temp files so a chatty
/// child can never block on a full pipe. Returns (exit_code, stdout, stderr).
pub fn run_cmd(
    bin: &Path,
    args: &[&str],
    cwd: Option<&str>,
    path_env: &str,
    timeout: std::time::Duration,
) -> Result<(i32, String, String), String> {
    let id = random_hex(6);
    let tmp = std::env::temp_dir();
    let (op, ep) = (tmp.join(format!("handoff-{id}.out")), tmp.join(format!("handoff-{id}.err")));
    let mut cmd = std::process::Command::new(bin);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(File::create(&op).map_err(|e| e.to_string())?)
        .stderr(File::create(&ep).map_err(|e| e.to_string())?);
    if !path_env.is_empty() {
        cmd.env("PATH", path_env);
    }
    if let Some(c) = cwd {
        cmd.current_dir(c);
    }
    let mut child = cmd.spawn().map_err(|e| format!("cannot run {}: {e}", bin.display()))?;
    let start = std::time::Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.code().unwrap_or(-1),
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = std::fs::remove_file(&op);
                    let _ = std::fs::remove_file(&ep);
                    return Err(format!("{} timed out after {}s", bin.display(), timeout.as_secs()));
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let out = std::fs::read_to_string(&op).unwrap_or_default();
    let err = std::fs::read_to_string(&ep).unwrap_or_default();
    let _ = std::fs::remove_file(&op);
    let _ = std::fs::remove_file(&ep);
    Ok((code, out, err))
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() + 0 && i + 2 <= b.len() - 1 {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn basename(p: &str) -> String {
    p.trim_end_matches('/').rsplit('/').next().unwrap_or(p).to_string()
}
