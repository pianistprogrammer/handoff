use crate::model::Harness;
use crate::settings::Settings;
use crate::util::home_dir;
use serde::Serialize;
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

/// What a tool's data folder is called, how it can be overridden, and what lives inside.
struct Spec {
    harness: Harness,
    env: &'static str,
    what: &'static str,
}

const SPECS: [Spec; 6] = [
    Spec { harness: Harness::Claude, env: "CLAUDE_HOME", what: "Sessions live in projects/ inside this folder" },
    Spec { harness: Harness::Codex, env: "CODEX_HOME", what: "Sessions live in sessions/ inside this folder" },
    Spec { harness: Harness::Pi, env: "PI_CODING_AGENT_DIR", what: "Sessions live in sessions/ inside this folder" },
    Spec { harness: Harness::OpenCode, env: "OPENCODE_DATA_HOME", what: "Reads opencode.db inside this folder" },
    Spec { harness: Harness::Copilot, env: "COPILOT_HOME", what: "Sessions live in session-state/ inside this folder" },
    Spec { harness: Harness::VsCode, env: "VSCODE_SUPPORT_HOME", what: "Contains the Code and Code - Insiders folders" },
];

fn builtin_default(h: Harness, env: &dyn Fn(&str) -> Option<String>) -> PathBuf {
    let home = home_dir();
    match h {
        Harness::Claude => home.join(".claude"),
        Harness::Codex => home.join(".codex"),
        Harness::Pi => home.join(".pi/agent"),
        Harness::OpenCode => match env("XDG_DATA_HOME") {
            Some(x) if !x.is_empty() => PathBuf::from(x).join("opencode"),
            _ => home.join(".local/share/opencode"),
        },
        Harness::Copilot => home.join(".copilot"),
        Harness::VsCode => home.join("Library/Application Support"),
    }
}

/// One row of the settings page.
#[derive(Serialize, Clone, Debug)]
pub struct DirInfo {
    pub harness: Harness,
    pub name: &'static str,
    pub what: &'static str,
    pub env_var: &'static str,
    /// The tool's built-in default location.
    pub default_path: String,
    /// What "reset" returns to: the environment variable if it is set, else the default.
    pub fallback_path: String,
    /// The folder Handoff is actually reading.
    pub effective_path: String,
    /// "default" | "env" | "custom"
    pub source: &'static str,
    /// The user's saved override, if any.
    pub custom: Option<String>,
    pub exists: bool,
}

pub fn describe_with(settings: &Settings, env: &dyn Fn(&str) -> Option<String>) -> Vec<DirInfo> {
    SPECS
        .iter()
        .map(|s| {
            let default = builtin_default(s.harness, env).to_string_lossy().to_string();
            let env_value = env(s.env).filter(|v| !v.is_empty());
            let custom = settings.dirs.get(&s.harness).filter(|v| !v.trim().is_empty()).cloned();
            let (effective, source) = match (&custom, &env_value) {
                (Some(c), _) => (c.clone(), "custom"),
                (None, Some(e)) => (e.clone(), "env"),
                (None, None) => (default.clone(), "default"),
            };
            DirInfo {
                harness: s.harness,
                name: s.harness.name(),
                what: s.what,
                env_var: s.env,
                fallback_path: env_value.clone().unwrap_or_else(|| default.clone()),
                default_path: default,
                exists: std::path::Path::new(&effective).is_dir(),
                effective_path: effective,
                source,
                custom,
            }
        })
        .collect()
}

pub fn process_env(k: &str) -> Option<String> {
    std::env::var(k).ok()
}

impl Paths {
    /// Resolve every tool's folder: saved override > environment variable > built-in default.
    pub fn resolve_with(settings: &Settings, env: &dyn Fn(&str) -> Option<String>) -> Self {
        let info = describe_with(settings, env);
        let get = |h: Harness| PathBuf::from(&info.iter().find(|i| i.harness == h).unwrap().effective_path);
        Paths {
            claude: get(Harness::Claude),
            codex: get(Harness::Codex),
            pi: get(Harness::Pi),
            opencode: get(Harness::OpenCode),
            copilot: get(Harness::Copilot),
            vscode: get(Harness::VsCode),
        }
    }

    pub fn from_env() -> Self {
        Paths::resolve_with(&Settings::load(), &process_env)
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
