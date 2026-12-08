# Handoff

**Pick a coding-agent session from any tool, choose which tool to continue it in, and Handoff opens a terminal with it resumed.**

Started a conversation in Codex and want Claude Code to pick it up? Have a chat in VS Code Copilot you'd like to continue in the terminal? Handoff lists every session on your machine in one place and moves the conversation across — no copy-pasting, no fiddly commands.

<p align="center">
  <img src="docs/screenshot-dark.png" alt="Handoff showing a list of sessions from several tools and a 'Continue in' picker" width="880">
</p>

<details>
<summary>Light mode</summary>

<p align="center"><img src="docs/screenshot-light.png" alt="Handoff in light mode" width="880"></p>

</details>

*(Screenshots use fictional demo data — see [`docs/demo`](docs/demo).)*

## Supported tools

| Tool | Read sessions | Continue here |
| --- | :---: | :---: |
| Claude Code | ✅ | ✅ |
| Codex | ✅ | ✅ |
| Pi | ✅ | ✅ |
| OpenCode | ✅ | ✅ |
| Copilot CLI | ✅ | resume only |
| VS Code Copilot Chat (Code + Insiders) | ✅ | opens the workspace |

## How it works

1. Select a session on the left (search with `/`, filter by tool, `↑`/`↓` to move).
2. Under **Continue in**, choose a tool. The default is the session's own tool, which is a plain resume.
3. If the target is a different tool, **Include** lets you carry over everything or only the last 100 / 50 / 20 / 10 messages.
4. Click **Open in Terminal** (or press `Enter`).

Choosing a different tool creates a *new* native session for it from the conversation's user/assistant text and opens it.
The original session is never modified. Tool calls, thinking blocks and file snapshots are not carried over — only the dialogue.

**Delete** (top right, or `⌘⌫`) permanently removes a session from its own tool's history after a confirmation. Files are only
removed if they sit inside that tool's own store; Codex and OpenCode are deleted through their own CLIs so their bookkeeping
stays consistent. VS Code chats can't be deleted from Handoff (VS Code keeps its own index of them).

Handoff itself only reads and writes local files and launches local CLIs; it makes no network connections.

## Settings

If a tool keeps its data somewhere other than the usual place, open **Settings** (the ⚙ button, or `⌘,`). It shows, for every
tool, the folder Handoff is reading right now, where that came from — *Default*, *From `$ENV_VAR`* or *Custom* — whether the
folder exists, how many sessions were found in it, and where the tool's CLI was found. Type a path or use **Choose…**, check it
with **Show in Finder**, and **Reset** returns to the default (or to the tool's environment variable if you have one set).

<p align="center">
  <img src="docs/screenshot-settings.png" alt="Handoff settings page listing each tool's data folder" width="880">
</p>

Precedence is: your saved folder → the tool's environment variable (`CLAUDE_HOME`, `CODEX_HOME`, `PI_CODING_AGENT_DIR`,
`OPENCODE_DATA_HOME`, `COPILOT_HOME`, `VSCODE_SUPPORT_HOME`) → the built-in default. Settings are saved to
`~/Library/Application Support/Handoff/settings.json` and apply immediately, without a restart.

## Download

Grab **`Handoff-arm64.zip`** from the [latest release](https://github.com/pianistprogrammer/handoff/releases/latest),
unzip it, and drag `Handoff.app` to Applications. It is signed with a Developer ID and notarized by Apple, so it opens
without any Gatekeeper warning. (Apple Silicon Macs only.)

## Requirements

- macOS on Apple Silicon (the build scripts target `arm64`)
- At least one of the supported tools installed, and Terminal.app or iTerm
- To build from source: Rust, Node.js, and the Tauri prerequisites

## Build

```sh
npm install
./scripts/install.sh      # build, install to ~/Applications, relaunch
```

`./scripts/package.sh` builds `dist/Handoff-arm64.zip` for sharing: personal paths stripped, signed with your Developer ID
certificate if one is in the keychain (ad-hoc otherwise), and notarized + stapled when a `handoff-notary` login is stored
(`xcrun notarytool store-credentials handoff-notary …`). An un-notarized build makes macOS ask the recipient to right-click → Open
on first launch.

```sh
cd src-tauri
cargo test                                         # round-trip tests for every file-based writer
cargo run --example probe -- list 20               # discover sessions from the command line
cargo run --example probe -- handoff claude <id-prefix> codex
```

Non-standard locations can be set in Settings or with the environment variables listed above.

## Under the hood (`src-tauri/src`)

| file | job |
| --- | --- |
| `providers/{claude,codex,pi,opencode,copilot,vscode}.rs` | discover sessions, read a transcript, write a native session, build the resume command |
| `providers/mod.rs` | scan everything in parallel, normalise turns, `hand_off()`, `delete()` |
| `launch.rs` | writes a self-deleting `.command` script and opens it in Terminal / iTerm |
| `lib.rs` | Tauri commands used by the UI |
| `../ui/` | plain HTML/CSS/JS, no build step |

Where it looks: `~/.claude/projects`, `~/.codex/sessions`, `~/.pi/agent/sessions`, `~/.local/share/opencode/opencode.db`
(read-only; writes go through `opencode session import`), `~/.copilot/session-state`, and VS Code's
`…/Code*/User/workspaceStorage/*/chatSessions` — an append-only patch log that is replayed on demand. Listing reads only the
first lines of each file, so hundreds of MB of VS Code history still scan in about a second. Sub-agent runs (Pi
`parentSession`, Codex/OpenCode children, Claude `subagents/`) are hidden.

## Caveats

- Each tool's session format is undocumented and can change in an update; if a hand-off stops working after you upgrade a
  tool, that format is the first suspect.
- Copilot CLI and VS Code chats are sources only — you can hand them to other tools, but nothing can be handed back to them.
- Cursor chats are not supported.

## Acknowledgements

The idea, and part of the research into each tool's on-disk format, comes from
[aytzey/showagent](https://github.com/aytzey/showagent) (MIT). Handoff is an independent implementation with a deliberately
smaller, picker-first interface.
