use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Harness {
    Claude,
    Codex,
    Pi,
    OpenCode,
    Copilot,
    VsCode,
}

impl Harness {
    pub const ALL: [Harness; 6] = [
        Harness::Claude,
        Harness::Codex,
        Harness::Pi,
        Harness::OpenCode,
        Harness::Copilot,
        Harness::VsCode,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Harness::Claude => "Claude Code",
            Harness::Codex => "Codex",
            Harness::Pi => "Pi",
            Harness::OpenCode => "OpenCode",
            Harness::Copilot => "Copilot",
            Harness::VsCode => "VS Code Copilot",
        }
    }

    /// Executable that resumes this harness's sessions.
    pub fn binary(self) -> &'static str {
        match self {
            Harness::Claude => "claude",
            Harness::Codex => "codex",
            Harness::Pi => "pi",
            Harness::OpenCode => "opencode",
            Harness::Copilot => "copilot",
            Harness::VsCode => "code",
        }
    }

    /// Whether Handoff can write a native session for this harness
    /// (i.e. whether it can be the *target* of a hand-off).
    pub fn can_receive(self) -> bool {
        !matches!(self, Harness::Copilot | Harness::VsCode)
    }
}

/// One resumable session discovered on disk.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Session {
    pub harness: Harness,
    pub id: String,
    /// Workspace directory the session ran in ("" if unknown).
    pub cwd: String,
    /// Directory the resume command must be launched from.
    pub launch_cwd: String,
    /// Best human-readable name (harness-provided title, else first user message).
    pub title: String,
    pub last_user: String,
    /// Last activity, epoch milliseconds.
    pub updated_ms: i64,
    /// Backing file (jsonl) when the harness stores one per session.
    pub file: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Turn {
    pub role: String, // "user" | "assistant"
    pub text: String,
}
