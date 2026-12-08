pub mod claude;
pub mod codex;
pub mod copilot;
pub mod opencode;
pub mod pi;
pub mod vscode;

use crate::model::*;
use crate::paths::Paths;
use crate::util::*;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Everything provider code needs from the outside world.
#[derive(Clone, Debug)]
pub struct Ctx {
    pub paths: Paths,
    /// PATH of the user's login shell (GUI apps launched from Finder only
    /// inherit a minimal PATH, so we ask the shell the user actually uses).
    pub path_env: String,
}

impl Ctx {
    pub fn detect() -> Ctx {
        Ctx { paths: Paths::from_env(), path_env: login_path() }
    }

    /// Same login PATH, different data folders (after the user changes settings).
    pub fn with_settings(&self, settings: &crate::settings::Settings) -> Ctx {
        Ctx {
            paths: Paths::resolve_with(settings, &crate::paths::process_env),
            path_env: self.path_env.clone(),
        }
    }

    pub fn bin(&self, h: Harness) -> Result<PathBuf, String> {
        find_in_path(h.binary(), &self.path_env)
            .ok_or_else(|| format!("{} CLI (`{}`) was not found on your PATH", h.name(), h.binary()))
    }

    pub fn installed(&self, h: Harness) -> bool {
        if h == Harness::VsCode {
            return vscode::app_installed();
        }
        find_in_path(h.binary(), &self.path_env).is_some()
    }
}

pub fn find_in_path(name: &str, path_env: &str) -> Option<PathBuf> {
    for dir in path_env.split(':').filter(|d| !d.is_empty()) {
        let p = Path::new(dir).join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn fallback_path() -> String {
    let h = home_dir();
    let mut dirs: Vec<String> = [".local/bin", ".npm-global/bin", ".opencode/bin", ".cargo/bin", ".bun/bin"]
        .iter()
        .map(|d| h.join(d).to_string_lossy().to_string())
        .collect();
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(String::from));
    if let Ok(p) = std::env::var("PATH") {
        dirs.push(p);
    }
    dirs.join(":")
}

fn login_path() -> String {
    let marker = "__HANDOFF_PATH__";
    let script = format!("printf '{marker}%s{marker}' \"$PATH\"");
    let res = run_cmd(
        Path::new("/bin/zsh"),
        &["-ilc", &script],
        None,
        "",
        Duration::from_secs(10),
    );
    if let Ok((0, out, _)) = res {
        if let Some(s) = out.split(marker).nth(1) {
            if !s.is_empty() {
                // login PATH first, then fallbacks for anything it missed
                return format!("{s}:{}", fallback_path());
            }
        }
    }
    fallback_path()
}

pub fn summarize(h: Harness, id: String, cwd: &str, turns: &[Turn], now: i64, file: String) -> Session {
    let (first, last) = user_previews(turns);
    Session {
        harness: h,
        id,
        cwd: cwd.to_string(),
        launch_cwd: cwd.to_string(),
        title: first,
        last_user: last,
        updated_ms: now + turns.len() as i64,
        file,
    }
}

pub fn user_previews(turns: &[Turn]) -> (String, String) {
    let mut first = String::new();
    let mut last = String::new();
    for t in turns.iter().filter(|t| t.role == "user") {
        let p = preview(&t.text);
        if p.is_empty() {
            continue;
        }
        if first.is_empty() {
            first = p.clone();
        }
        last = p;
    }
    (first, last)
}

/// Discover sessions across every harness, newest first.
pub fn discover_all(paths: &Paths) -> Vec<Session> {
    let mut jobs: Vec<(Harness, PathBuf)> = Vec::new();
    jobs.extend(claude::discover(paths).into_iter().map(|f| (Harness::Claude, f)));
    jobs.extend(codex::discover(paths).into_iter().map(|f| (Harness::Codex, f)));
    jobs.extend(pi::discover(paths).into_iter().map(|f| (Harness::Pi, f)));
    jobs.extend(vscode::discover(paths).into_iter().map(|f| (Harness::VsCode, f)));

    let threads = 8usize;
    let chunk = jobs.len().div_ceil(threads).max(1);
    let mut out: Vec<Session> = std::thread::scope(|s| {
        let handles: Vec<_> = jobs
            .chunks(chunk)
            .map(|c| {
                s.spawn(move || {
                    c.iter()
                        .filter_map(|(h, f)| match h {
                            Harness::Claude => claude::parse(f),
                            Harness::Codex => codex::parse(f),
                            Harness::Pi => pi::parse(f),
                            Harness::VsCode => vscode::parse(f),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    // Codex keeps human-readable thread names in a side index.
    let names = codex::thread_names(paths);
    for s in out.iter_mut().filter(|s| s.harness == Harness::Codex) {
        if let Some(n) = names.get(&s.id) {
            s.title = preview(n);
        }
    }
    out.extend(opencode::discover(paths));
    out.extend(copilot::discover(paths));
    out.sort_by(|a, b| b.updated_ms.cmp(&a.updated_ms));
    out
}

/// Merge consecutive same-role turns and make sure the conversation opens
/// with a user turn, so every target harness accepts it.
pub fn normalize(turns: Vec<Turn>) -> Vec<Turn> {
    let mut out: Vec<Turn> = Vec::new();
    for t in turns {
        match out.last_mut() {
            Some(last) if last.role == t.role => {
                last.text.push_str("\n\n");
                last.text.push_str(&t.text);
            }
            _ => out.push(t),
        }
    }
    while out.first().map(|t| t.role != "user").unwrap_or(false) {
        out.remove(0);
    }
    out
}

pub fn transcript(ctx: &Ctx, s: &Session) -> Result<Vec<Turn>, String> {
    let r = match s.harness {
        Harness::Claude => claude::transcript(&s.file).map_err(|e| e.to_string()),
        Harness::Codex => codex::transcript(&s.file).map_err(|e| e.to_string()),
        Harness::Pi => pi::transcript(&s.file).map_err(|e| e.to_string()),
        Harness::Copilot => copilot::transcript(&s.file).map_err(|e| e.to_string()),
        Harness::VsCode => vscode::transcript(&s.file).map_err(|e| e.to_string()),
        Harness::OpenCode => opencode::transcript(&ctx.paths, &s.id),
    }?;
    Ok(normalize(r))
}

pub fn write(ctx: &Ctx, target: Harness, cwd: &str, turns: &[Turn]) -> Result<Session, String> {
    match target {
        Harness::Claude => claude::write(&ctx.paths, cwd, turns),
        Harness::Codex => codex::write(&ctx.paths, cwd, turns),
        Harness::Pi => pi::write(&ctx.paths, cwd, turns),
        Harness::OpenCode => opencode::write(ctx, cwd, turns),
        Harness::Copilot => Err("Copilot can't receive sessions yet (it can still be a source)".into()),
        Harness::VsCode => Err("VS Code can't receive sessions (it is a source only)".into()),
    }
}

pub fn resume_argv(s: &Session) -> Vec<String> {
    match s.harness {
        Harness::Claude => claude::resume_argv(s),
        Harness::Codex => codex::resume_argv(s),
        Harness::Pi => pi::resume_argv(s),
        Harness::OpenCode => opencode::resume_argv(s),
        Harness::Copilot => copilot::resume_argv(s),
        Harness::VsCode => vec![], // opened as a workspace in the editor, see launch::open_in_vscode
    }
}

/// Result of "continue this session in <target>".
pub struct HandOff {
    pub session: Session,
    pub converted: bool,
    pub turns: usize,
}

pub fn hand_off(ctx: &Ctx, source: &Session, target: Harness, last_n: Option<usize>) -> Result<HandOff, String> {
    if source.harness == target {
        return Ok(HandOff { session: source.clone(), converted: false, turns: 0 });
    }
    let cwd = existing_dir(&source.launch_cwd)
        .or_else(|| existing_dir(&source.cwd))
        .ok_or_else(|| {
            format!("The workspace folder for this session no longer exists ({})", if source.cwd.is_empty() { "unknown" } else { &source.cwd })
        })?;
    let mut turns = transcript(ctx, source)?;
    if let Some(n) = last_n.filter(|n| *n > 0 && *n < turns.len()) {
        // keep the most recent n messages; normalize() re-opens on a user turn
        turns = normalize(turns.split_off(turns.len() - n));
    }
    if turns.is_empty() {
        return Err("This session has no messages to carry over".into());
    }
    let session = write(ctx, target, &cwd, &turns)?;
    Ok(HandOff { session, converted: true, turns: turns.len() })
}

fn inside(root: &Path, file: &Path) -> bool {
    match (root.canonicalize(), file.canonicalize()) {
        (Ok(r), Ok(f)) => f.starts_with(r),
        _ => false,
    }
}

fn remove_checked(root: &Path, file: &Path, what: &str) -> Result<(), String> {
    if !inside(root, file) {
        return Err(format!("refusing to delete {what}: {} is outside {}", file.display(), root.display()));
    }
    if file.is_dir() {
        std::fs::remove_dir_all(file)
    } else {
        std::fs::remove_file(file)
    }
    .map_err(|e| format!("could not delete {}: {e}", file.display()))
}

/// Permanently delete a session from its own harness's history.
pub fn delete(ctx: &Ctx, s: &Session) -> Result<(), String> {
    let p = &ctx.paths;
    match s.harness {
        Harness::Claude => {
            let file = Path::new(&s.file);
            if file.extension().map(|e| e != "jsonl").unwrap_or(true) {
                return Err("unexpected Claude session path".into());
            }
            let root = p.claude.join("projects");
            remove_checked(&root, file, "Claude session")?;
            // per-session companion folder (tool results, subagents), same name as the id
            let companion = file.with_extension("");
            if companion.is_dir() {
                let _ = remove_checked(&root, &companion, "Claude session folder");
            }
            Ok(())
        }
        Harness::Pi => {
            let file = Path::new(&s.file);
            if file.extension().map(|e| e != "jsonl").unwrap_or(true) {
                return Err("unexpected Pi session path".into());
            }
            remove_checked(&pi::session_root(p), file, "Pi session")
        }
        Harness::Codex => {
            // let codex keep its own bookkeeping consistent
            let bin = ctx.bin(Harness::Codex)?;
            let cwd = existing_dir(&s.launch_cwd).or_else(|| existing_dir(&s.cwd));
            let (code, out, err) = run_cmd(&bin, &["delete", "--force", &s.id], cwd.as_deref(), &ctx.path_env, Duration::from_secs(60))?;
            if code != 0 {
                return Err(format!("codex delete failed: {} {}", out.trim(), err.trim()));
            }
            Ok(())
        }
        Harness::OpenCode => {
            let bin = ctx.bin(Harness::OpenCode)?;
            let cwd = existing_dir(&s.launch_cwd).or_else(|| existing_dir(&s.cwd));
            let (code, out, err) = run_cmd(&bin, &["session", "delete", &s.id], cwd.as_deref(), &ctx.path_env, Duration::from_secs(60))?;
            if code != 0 {
                return Err(format!("opencode delete failed: {} {}", out.trim(), err.trim()));
            }
            Ok(())
        }
        Harness::Copilot => copilot::delete(p, s),
        Harness::VsCode => Err("VS Code keeps an index of its chats; delete this one from VS Code's own Chat history".into()),
    }
}
