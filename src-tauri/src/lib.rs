pub mod launch;
pub mod model;
pub mod paths;
pub mod providers;
pub mod util;

use model::*;
use providers::Ctx;
use serde::Serialize;
use std::sync::OnceLock;

fn ctx() -> &'static Ctx {
    static C: OnceLock<Ctx> = OnceLock::new();
    C.get_or_init(Ctx::detect)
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
        let turns = providers::transcript(ctx(), &session)?;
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

#[tauri::command]
async fn delete_session(session: Session) -> Result<(), String> {
    blocking(move || providers::delete(ctx(), &session)).await?
}

pub fn run() {
    // Resolve the login-shell PATH in the background so the first scan is instant.
    std::thread::spawn(|| {
        ctx();
    });
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            list_sessions,
            harness_info,
            terminal_list,
            load_preview,
            continue_session,
            delete_session
        ])
        .run(tauri::generate_context!())
        .expect("error while running Handoff");
}
