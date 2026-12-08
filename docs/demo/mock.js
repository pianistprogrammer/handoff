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
window.__TAURI__ = { core: { invoke: async (cmd, args) => {
  await new Promise((r) => setTimeout(r, 60));
  if (cmd === "list_sessions") return sessions;
  if (cmd === "harness_info") return ["claude", "codex", "pi", "opencode", "copilot", "vscode"].map((h) => ({ harness: h, name: h, installed: true, can_receive: h !== "copilot" && h !== "vscode" }));
  if (cmd === "terminal_list") return [{ id: "terminal", name: "Terminal" }];
  if (cmd === "load_preview") return { turns, total: 28 };
  if (cmd === "delete_session") { sessions = sessions.filter((s) => s.id !== args.session.id); return; }
  if (cmd === "continue_session") return { command: "demo", converted: args.target !== args.session.harness, turns: 28, target: args.target };
} } };
