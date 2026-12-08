pub mod launch;
pub mod model;
pub mod paths;
pub mod providers;
pub mod settings;
pub mod util;

use model::*;
use providers::Ctx;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::RwLock;

static CTX: RwLock<Option<Ctx>> = RwLock::new(None);

/// Current context (data folders + login PATH). Rebuilt when settings change.
fn ctx() -> Ctx {
    if let Some(c) = CTX.read().unwrap().as_ref() {
        return c.clone();
    }
    let mut w = CTX.write().unwrap();
    if let Some(c) = w.as_ref() {
        return c.clone();
    }
    let c = Ctx::detect();
    *w = Some(c.clone());
    c
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct HarnessInfo {
    harness: Harness,
    name: &'static str,
    installed: bool,
    can_receive: bool,
}

#[derive(Serialize)]
struct Preview {
    turns: Vec<Turn>,
    total: usize,
}

#[derive(Serialize)]
struct Outcome {
    command: String,
    converted: bool,
    turns: usize,
    target: Harness,
}

#[tauri::command]
async fn list_sessions() -> Result<Vec<Session>, String> {
    blocking(|| providers::discover_all(&ctx().paths)).await
}

#[tauri::command]
async fn harness_info() -> Result<Vec<HarnessInfo>, String> {
    blocking(|| {
        Harness::ALL
            .iter()
            .map(|h| HarnessInfo { harness: *h, name: h.name(), installed: ctx().installed(*h), can_receive: h.can_receive() })
            .collect()
    })
    .await
}

#[tauri::command]
async fn terminal_list() -> Result<Vec<launch::TerminalInfo>, String> {
    Ok(launch::terminals())
}

#[tauri::command]
async fn load_preview(session: Session) -> Result<Preview, String> {
    blocking(move || {
        let turns = providers::transcript(&ctx(), &session)?;
        let total = turns.len();
        let start = total.saturating_sub(40);
        let clip = |t: &Turn| {
            let mut text: String = t.text.chars().take(1800).collect();
            if t.text.chars().count() > 1800 {
                text.push('…');
            }
            Turn { role: t.role.clone(), text }
        };
        Ok(Preview { turns: turns[start..].iter().map(clip).collect(), total })
    })
    .await?
}

#[tauri::command]
async fn continue_session(session: Session, target: Harness, terminal: String, last_n: Option<usize>) -> Result<Outcome, String> {
    blocking(move || {
        let c = ctx();
        let c = &c;
        if session.harness == Harness::VsCode && target == Harness::VsCode {
            let folder = util::existing_dir(&session.launch_cwd).unwrap_or_default();
            launch::open_in_vscode(c, &session.file, &folder)?;
            return Ok(Outcome { command: format!("open -a \"{}\" {}", providers::vscode::app_name(&session.file), util::shell_quote(&folder)), converted: false, turns: 0, target });
        }
        if !c.installed(target) {
            return Err(format!("{} isn't installed (`{}` not found on PATH)", target.name(), target.binary()));
        }
        let hand = providers::hand_off(c, &session, target, last_n)?;
        let cwd = util::existing_dir(&hand.session.launch_cwd)
            .or_else(|| util::existing_dir(&hand.session.cwd))
            .unwrap_or_default();
        let argv = providers::resume_argv(&hand.session);
        let label = if hand.converted {
            format!("Handoff → {} (from {}, {} messages)", target.name(), session.harness.name(), hand.turns)
        } else {
            format!("Handoff → resuming in {}", target.name())
        };
        launch::open_in_terminal(c, &terminal, &cwd, &argv, &label)?;
        Ok(Outcome { command: launch::command_line(&cwd, &argv), converted: hand.converted, turns: hand.turns, target })
    })
    .await?
}

#[derive(Serialize)]
struct CliInfo {
    harness: Harness,
    name: &'static str,
    /// Executable name (or app name for VS Code).
    binary: String,
    /// Where it was found, if it was.
    path: Option<String>,
}

#[derive(Serialize)]
struct SettingsView {
    dirs: Vec<paths::DirInfo>,
    clis: Vec<CliInfo>,
    settings_file: String,
}

fn settings_view() -> SettingsView {
    let c = ctx();
    let dirs = paths::describe_with(&settings::Settings::load(), &paths::process_env);
    let clis = Harness::ALL
        .iter()
        .map(|h| {
            if *h == Harness::VsCode {
                let p = providers::vscode::app_path();
                CliInfo {
                    harness: *h,
                    name: h.name(),
                    binary: p.as_ref().and_then(|p| p.file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "Visual Studio Code.app".into()),
                    path: p.map(|p| p.to_string_lossy().to_string()),
                }
            } else {
                CliInfo {
                    harness: *h,
                    name: h.name(),
                    binary: h.binary().to_string(),
                    path: providers::find_in_path(h.binary(), &c.path_env).map(|p| p.to_string_lossy().to_string()),
                }
            }
        })
        .collect();
    SettingsView { dirs, clis, settings_file: settings::settings_file().to_string_lossy().to_string() }
}

#[tauri::command]
async fn get_settings() -> Result<SettingsView, String> {
    blocking(settings_view).await
}

/// `dirs`: the complete set of overrides the user wants. A missing/null/empty entry means "no override".
#[tauri::command]
async fn save_settings(dirs: HashMap<Harness, Option<String>>) -> Result<SettingsView, String> {
    blocking(move || {
        let mut s = settings::Settings::default();
        for (h, v) in dirs {
            if let Some(v) = v.filter(|v| !v.trim().is_empty()) {
                let norm = settings::normalize_dir(&v).map_err(|e| format!("{}: {e}", h.name()))?;
                s.dirs.insert(h, norm);
            }
        }
        s.save_to(&settings::settings_file())?;
        let new = ctx().with_settings(&s);
        *CTX.write().unwrap() = Some(new);
        Ok(settings_view())
    })
    .await?
}

#[derive(Serialize)]
struct DirCheck {
    normalized: Option<String>,
    exists: bool,
    error: Option<String>,
}

/// Live validation while the user types a folder.
#[tauri::command]
async fn check_dir(path: String) -> Result<DirCheck, String> {
    Ok(match settings::normalize_dir(&path) {
        Ok(n) => DirCheck { exists: std::path::Path::new(&n).is_dir(), normalized: Some(n), error: None },
        Err(e) => DirCheck { normalized: None, exists: false, error: Some(e) },
    })
}

/// Show a folder in Finder.
#[tauri::command]
async fn reveal_path(path: String) -> Result<(), String> {
    blocking(move || {
        let p = std::path::Path::new(&path);
        if !p.exists() {
            return Err("that folder doesn't exist".to_string());
        }
        let c = ctx();
        let (code, _, err) = util::run_cmd(std::path::Path::new("/usr/bin/open"), &[&path], None, &c.path_env, std::time::Duration::from_secs(10))?;
        if code != 0 {
            return Err(err.trim().to_string());
        }
        Ok(())
    })
    .await?
}

#[tauri::command]
async fn delete_session(session: Session) -> Result<(), String> {
    blocking(move || providers::delete(&ctx(), &session)).await?
}

pub fn run() {
    // Resolve the login-shell PATH in the background so the first scan is instant.
    std::thread::spawn(|| {
        ctx();
    });
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            list_sessions,
            harness_info,
            terminal_list,
            load_preview,
            continue_session,
            delete_session,
            get_settings,
            save_settings,
            check_dir,
            reveal_path
        ])
        .run(tauri::generate_context!())
        .expect("error while running Handoff");
}
