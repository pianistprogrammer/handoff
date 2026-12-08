use crate::providers::Ctx;
use crate::util::*;
use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Clone)]
pub struct TerminalInfo {
    pub id: &'static str,
    pub name: &'static str,
}

const TERMINALS: [(&str, &str, &str); 2] = [
    ("terminal", "Terminal", "/System/Applications/Utilities/Terminal.app"),
    ("iterm", "iTerm", "/Applications/iTerm.app"),
];

pub fn terminals() -> Vec<TerminalInfo> {
    TERMINALS
        .iter()
        .filter(|(_, _, p)| Path::new(p).exists() || p.contains("Terminal.app"))
        .map(|(id, name, _)| TerminalInfo { id, name })
        .collect()
}

pub fn command_line(cwd: &str, argv: &[String]) -> String {
    let cmd = argv.iter().map(|a| shell_quote(a)).collect::<Vec<_>>().join(" ");
    if cwd.is_empty() {
        cmd
    } else {
        format!("cd {} && {}", shell_quote(cwd), cmd)
    }
}

/// Build the script a terminal runs. It deletes itself, enters the
/// workspace, runs the agent, and leaves a shell open afterwards.
pub fn script_body(cwd: &str, argv: &[String], label: &str) -> String {
    let cmd = argv.iter().map(|a| shell_quote(a)).collect::<Vec<_>>().join(" ");
    let mut s = String::from("#!/bin/zsh -il\nrm -f -- \"$0\" 2>/dev/null\n");
    if !cwd.is_empty() {
        s.push_str(&format!("cd {} || {{ echo 'Workspace folder not found: {}'; exec zsh -l; }}\n", shell_quote(cwd), cwd.replace('\'', "")));
    }
    s.push_str("clear\n");
    s.push_str(&format!("echo {}\n", shell_quote(label)));
    s.push_str(&format!("{cmd}\n"));
    s.push_str("exec zsh -l\n");
    s
}

/// Open the workspace a VS Code chat belongs to; the chat is in that window's Chat history.
pub fn open_in_vscode(ctx: &Ctx, session_file: &str, folder: &str) -> Result<(), String> {
    let app = crate::providers::vscode::app_name(session_file);
    let mut args = vec!["-a", app];
    if !folder.is_empty() {
        args.push(folder);
    }
    let (code, _, err) = run_cmd(Path::new("/usr/bin/open"), &args, None, &ctx.path_env, std::time::Duration::from_secs(15))?;
    if code != 0 {
        return Err(format!("could not open {app}: {}", err.trim()));
    }
    Ok(())
}

pub fn open_in_terminal(ctx: &Ctx, terminal: &str, cwd: &str, argv: &[String], label: &str) -> Result<(), String> {
    let dir = home_dir().join("Library/Caches/Handoff");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // sweep stale scripts from crashed launches
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if mtime_ms(&e.path()) < now_ms() - 3_600_000 {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let path = dir.join(format!("launch-{}.command", random_hex(6)));
    std::fs::write(&path, script_body(cwd, argv, label)).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    let app = match terminal {
        "iterm" => "iTerm",
        _ => "Terminal",
    };
    let (code, _, err) = run_cmd(
        Path::new("/usr/bin/open"),
        &["-a", app, &path.to_string_lossy()],
        None,
        &ctx.path_env,
        std::time::Duration::from_secs(15),
    )?;
    if code != 0 {
        return Err(format!("could not open {app}: {}", err.trim()));
    }
    Ok(())
}
