use crate::util::home_dir;
use std::path::PathBuf;

/// Where each harness keeps its data. Overridable so tests never touch the
/// real stores.
#[derive(Clone, Debug)]
pub struct Paths {
    pub claude: PathBuf,   // ~/.claude
    pub codex: PathBuf,    // ~/.codex
    pub pi: PathBuf,       // ~/.pi/agent
    pub opencode: PathBuf, // ~/.local/share/opencode
    pub copilot: PathBuf,  // ~/.copilot
    pub vscode: PathBuf,   // ~/Library/Application Support (holds "Code" and "Code - Insiders")
}

impl Paths {
    pub fn from_env() -> Self {
        let home = home_dir();
        let env = |k: &str, d: PathBuf| std::env::var_os(k).map(PathBuf::from).unwrap_or(d);
        let opencode = match std::env::var_os("OPENCODE_DATA_HOME") {
            Some(v) => PathBuf::from(v),
            None => match std::env::var_os("XDG_DATA_HOME") {
                Some(x) => PathBuf::from(x).join("opencode"),
                None => home.join(".local/share/opencode"),
            },
        };
        Paths {
            claude: env("CLAUDE_HOME", home.join(".claude")),
            codex: env("CODEX_HOME", home.join(".codex")),
            pi: env("PI_CODING_AGENT_DIR", home.join(".pi/agent")),
            opencode,
            copilot: env("COPILOT_HOME", home.join(".copilot")),
            vscode: env("VSCODE_SUPPORT_HOME", home.join("Library/Application Support")),
        }
    }

    pub fn under(root: &std::path::Path) -> Self {
        Paths {
            claude: root.join(".claude"),
            codex: root.join(".codex"),
            pi: root.join(".pi/agent"),
            opencode: root.join("opencode"),
            copilot: root.join(".copilot"),
            vscode: root.join("Library/Application Support"),
        }
    }
}
