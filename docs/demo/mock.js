// Fictional demo data so README screenshots never contain real sessions.
// Used by loading ui/index.html with this script injected before app.js (see docs/demo/README.md).
const now = Date.now();
const S = (harness, id, title, cwd, mins) => ({ harness, id, title, cwd, launch_cwd: cwd, last_user: title, updated_ms: now - mins * 60000, file: "" });
const P = "/Users/dev/Projects/";
let sessions = [
  S("claude", "c1", "Refactor auth middleware to use JWT refresh tokens", P + "acme-api", 3),
  S("codex", "x1", "Add a dark mode toggle to the settings screen", P + "acme-mobile", 41),
  S("opencode", "o1", "Fix flaky checkout integration test", P + "acme-web", 130),
  S("vscode", "v1", "Migrate CSS modules to Tailwind", P + "acme-web", 300),
  S("pi", "p1", "Write a CLI to bulk-rename photos by date", P + "photo-tools", 1500),
  S("copilot", "g1", "Resolve the rebase conflicts on main", P + "acme-api", 1700),
  S("claude", "c2", "Explain the caching strategy in this repo", P + "acme-web", 4300),
  S("codex", "x2", "Set up GitHub Actions to publish releases", P + "acme-mobile", 5900),
  S("opencode", "o2", "Profile and speed up the nightly import job", P + "data-pipeline", 9000),
  S("vscode", "v2", "Add pagination to the orders endpoint", P + "acme-api", 12000),
];
const turns = [
  { role: "user", text: "The settings screen ignores the system theme. Can you add a dark mode toggle and remember the choice?" },
  { role: "assistant", text: "I'll add a `ThemeProvider` that reads the system setting by default, a toggle in `SettingsScreen.tsx`, and persist the choice in storage so it survives restarts." },
  { role: "user", text: "Also make sure the Android status bar follows it." },
  { role: "assistant", text: "Done. The toggle switches light, dark and system. The status bar style now follows the active theme, and I added tests for the persistence logic." },
];
const H = "/Users/dev/";
const mkDir = (harness, name, what, env_var, def, extra = {}) => ({ harness, name, what, env_var, default_path: def, fallback_path: def, effective_path: def, source: "default", custom: null, exists: true, ...extra });
let settingsView = {
  settings_file: H + "Library/Application Support/Handoff/settings.json",
  dirs: [
    mkDir("claude", "Claude Code", "Sessions live in projects/ inside this folder", "CLAUDE_HOME", H + ".claude"),
    mkDir("codex", "Codex", "Sessions live in sessions/ inside this folder", "CODEX_HOME", H + ".codex", { effective_path: "/Volumes/Work/codex-data", source: "custom", custom: "/Volumes/Work/codex-data" }),
    mkDir("pi", "Pi", "Sessions live in sessions/ inside this folder", "PI_CODING_AGENT_DIR", H + ".pi/agent"),
    mkDir("opencode", "OpenCode", "Reads opencode.db inside this folder", "OPENCODE_DATA_HOME", H + ".local/share/opencode", { effective_path: "/opt/data/opencode", fallback_path: "/opt/data/opencode", source: "env" }),
    mkDir("copilot", "Copilot", "Sessions live in session-state/ inside this folder", "COPILOT_HOME", H + ".copilot", { exists: false }),
    mkDir("vscode", "VS Code Copilot", "Contains the Code and Code - Insiders folders", "VSCODE_SUPPORT_HOME", H + "Library/Application Support"),
  ],
  clis: [
    { harness: "claude", name: "Claude Code", binary: "claude", path: H + ".local/bin/claude" },
    { harness: "codex", name: "Codex", binary: "codex", path: H + ".local/bin/codex" },
    { harness: "pi", name: "Pi", binary: "pi", path: "/opt/homebrew/bin/pi" },
    { harness: "opencode", name: "OpenCode", binary: "opencode", path: H + ".opencode/bin/opencode" },
    { harness: "copilot", name: "Copilot", binary: "copilot", path: null },
    { harness: "vscode", name: "VS Code Copilot", binary: "Visual Studio Code.app", path: "/Applications/Visual Studio Code.app" },
  ],
};
window.__TAURI__ = { dialog: { open: async () => "/Volumes/Work/claude-data" }, core: { invoke: async (cmd, args) => {
  await new Promise((r) => setTimeout(r, 60));
  if (cmd === "list_sessions") return sessions;
  if (cmd === "harness_info") return ["claude", "codex", "pi", "opencode", "copilot", "vscode"].map((h) => ({ harness: h, name: h, installed: true, can_receive: h !== "copilot" && h !== "vscode" }));
  if (cmd === "terminal_list") return [{ id: "terminal", name: "Terminal" }];
  if (cmd === "load_preview") return { turns, total: 28 };
  if (cmd === "delete_session") { sessions = sessions.filter((s) => s.id !== args.session.id); return; }
  if (cmd === "get_settings") return settingsView;
  if (cmd === "save_settings") return settingsView;
  if (cmd === "check_dir") return { normalized: args.path, exists: !args.path.includes("missing"), error: null };
  if (cmd === "reveal_path") return;
  if (cmd === "continue_session") return { command: "demo", converted: args.target !== args.session.harness, turns: 28, target: args.target };
} } };
