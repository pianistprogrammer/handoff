# Handoff

Pick a coding-agent session from **any** harness, choose which harness to continue it in,
and Handoff opens a terminal with it resumed. Nothing else.

Supported harnesses: Claude Code, Codex, Pi, OpenCode, Copilot CLI, and VS Code Copilot Chat (VS Code + Insiders).
Copilot CLI and VS Code chats are *sources only*: you can hand them to the other tools, but nothing can be handed back to them.
For a VS Code chat, "continue in VS Code" opens its workspace (the chat is in VS Code's Chat history).

## Use

1. Launch `Handoff.app` (installed to `~/Applications`).
2. Select a session on the left (search with `/`, filter by harness, `↑/↓` to move).
3. Under **Continue in**, choose a harness. The default is the session's own harness (a plain resume).
4. When the target differs from the session's own harness, **Include** lets you carry over all messages or just the last 100 / 50 / 20 / 10.
5. Click **Open in Terminal** (or press `Enter`).

**Delete** (top right, or `⌘⌫`) permanently removes a session from its own harness's history after a confirmation.
Claude/Pi/Copilot-CLI sessions are removed from disk (only if the file is inside that harness's store); Codex and OpenCode are deleted through their own CLIs so their bookkeeping stays consistent. VS Code chats can't be deleted from Handoff (VS Code keeps its own index of them).

Choosing a different harness creates a *new* native session for the target from the
conversation's user/assistant text and opens it. The original is never modified.
Tool calls, thinking blocks and file snapshots are not carried over — only the dialogue.

## How it works (`src-tauri/src`)

| file | job |
| --- | --- |
| `providers/{claude,codex,pi,opencode,copilot}.rs` | discover sessions, read a transcript, write a native session, build the resume command |
| `providers/mod.rs` | scan everything in parallel, normalise turns, `hand_off()` |
| `launch.rs` | writes a self-deleting `.command` script and opens it in Terminal / iTerm |
| `lib.rs` | Tauri commands used by the UI |
| `../ui/` | plain HTML/CSS/JS, no build step |

Storage it reads/writes: `~/.claude/projects`, `~/.codex/sessions`, `~/.pi/agent/sessions`,
`~/.local/share/opencode/opencode.db` (read-only; writes go through `opencode session import`),
`~/.copilot/session-state`, and VS Code's `…/Code*/User/workspaceStorage/*/chatSessions` (an append-only patch log, replayed on demand; listing reads only the first lines, so 700 MB of history still scans in ~1s). Sub-agent runs (Pi `parentSession`, Codex/OpenCode children, Claude `subagents/`) are hidden.

## Develop

```sh
npm install
cd src-tauri && cargo test                       # round-trip tests for every file-based writer
cargo run --example probe -- list 20             # discover sessions from the CLI
cargo run --example probe -- handoff claude <id-prefix> codex
cd .. && ./scripts/install.sh                      # build + install to ~/Applications (no duplicate in Spotlight)
```

Overrides: `CLAUDE_HOME`, `CODEX_HOME`, `PI_CODING_AGENT_DIR`, `OPENCODE_DATA_HOME`, `COPILOT_HOME`.

## Not done yet (sugar)

Copilot as a target, Ghostty/Warp launchers, a `--dangerous` toggle.

## Sharing

`./scripts/package.sh` builds `dist/Handoff-arm64.zip` (Apple Silicon only): personal paths stripped from the
binary, valid ad-hoc signature. It is **not notarized**, so on another Mac the first launch needs
right-click → Open (or `xattr -dr com.apple.quarantine Handoff.app`). The other person needs at least one
of the supported CLIs installed (`claude`, `codex`, `pi`, `opencode`, `copilot`) and Terminal.app or iTerm.
