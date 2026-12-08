const { invoke } = window.__TAURI__.core;

const HARNESS = {
  claude:   { name: "Claude Code", letter: "C" },
  codex:    { name: "Codex",       letter: "X" },
  pi:       { name: "Pi",          letter: "π" },
  opencode: { name: "OpenCode",    letter: "O" },
  copilot:  { name: "Copilot",     letter: "G" },
  vscode:   { name: "VS Code Copilot", short: "VS Code", letter: "V" },
};
const ORDER = ["claude", "codex", "pi", "opencode", "copilot", "vscode"];

const $ = (id) => document.getElementById(id);
const state = {
  sessions: [], info: {}, terminals: [], filter: "all", query: "",
  selected: null, target: null, busy: false, previewToken: 0, visible: [],
};

const key = (s) => `${s.harness}:${s.id}`;
const home = { path: null };

function esc(s) { return s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c])); }

function relTime(ms) {
  const d = Date.now() - ms;
  const m = Math.round(d / 60000);
  if (m < 1) return "just now";
  if (m < 60) return `${m}m ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h}h ago`;
  const days = Math.round(h / 24);
  if (days < 30) return `${days}d ago`;
  return new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
}

function groupOf(ms) {
  const start = new Date(); start.setHours(0, 0, 0, 0);
  const day = 86400000;
  if (ms >= start.getTime()) return "Today";
  if (ms >= start.getTime() - day) return "Yesterday";
  if (ms >= start.getTime() - 7 * day) return "Previous 7 days";
  if (ms >= start.getTime() - 30 * day) return "Previous 30 days";
  return "Older";
}

function shortPath(p) {
  if (!p) return "(unknown folder)";
  return p.replace(/^\/Users\/[^/]+/, "~");
}
function baseName(p) {
  if (!p) return "no folder";
  const s = shortPath(p).replace(/\/+$/, "");
  return s.split("/").pop() || s;
}

function badge(h, cls = "") {
  return `<span class="badge h-${h} ${cls}">${HARNESS[h].letter}</span>`;
}

/* ---------- list ---------- */
function matches(s) {
  if (state.filter !== "all" && s.harness !== state.filter) return false;
  const q = state.query.trim().toLowerCase();
  if (!q) return true;
  return [s.title, s.last_user, s.cwd, s.id, HARNESS[s.harness].name].some((f) => (f || "").toLowerCase().includes(q));
}

function renderChips() {
  const counts = { all: state.sessions.length };
  for (const s of state.sessions) counts[s.harness] = (counts[s.harness] || 0) + 1;
  const chips = [`<button class="chip ${state.filter === "all" ? "on" : ""}" data-f="all">All <span class="n">${counts.all}</span></button>`];
  for (const h of ORDER) {
    if (!counts[h]) continue;
    chips.push(`<button class="chip h-${h} ${state.filter === h ? "on" : ""}" data-f="${h}"><span class="dot"></span>${HARNESS[h].name} <span class="n">${counts[h]}</span></button>`);
  }
  $("chips").innerHTML = chips.join("");
}

function renderList() {
  const items = state.sessions.filter(matches);
  state.visible = items;
  if (!items.length) {
    $("list").innerHTML = `<div class="no-results">${state.sessions.length ? "No sessions match." : "No sessions found yet."}</div>`;
    return;
  }
  let html = "", last = "";
  for (const s of items) {
    const g = groupOf(s.updated_ms);
    if (g !== last) { html += `<div class="group">${g}</div>`; last = g; }
    const sel = state.selected && key(state.selected) === key(s) ? " sel" : "";
    html += `<div class="row${sel}" data-k="${esc(key(s))}">
      ${badge(s.harness)}
      <div><div class="t">${esc(s.title || "(untitled)")}</div>
      <div class="m"><span class="dir">${esc(baseName(s.launch_cwd || s.cwd))}</span><span class="when">${relTime(s.updated_ms)}</span></div></div></div>`;
  }
  $("list").innerHTML = html;
}

/* ---------- detail ---------- */
async function select(s, { scroll = false } = {}) {
  state.selected = s;
  state.target = s.harness === "vscode" ? (localStorage.getItem("handoff.vscodeTarget") || "claude") : s.harness;
  hideStatus();
  $("empty").hidden = true;
  $("detail").hidden = false;
  $("d-badge").className = `badge h-${s.harness}`;
  $("d-badge").textContent = HARNESS[s.harness].letter;
  $("d-title").textContent = s.title || "(untitled)";
  $("d-cwd").textContent = shortPath(s.launch_cwd || s.cwd);
  $("d-time").textContent = `${HARNESS[s.harness].name} · ${relTime(s.updated_ms)}`;
  renderList();
  renderTargets();
  if (scroll) document.querySelector(".row.sel")?.scrollIntoView({ block: "nearest" });
  loadPreview(s);
}

async function loadPreview(s) {
  const token = ++state.previewToken;
  const box = $("preview");
  box.innerHTML = `<div class="loading">Loading conversation…</div>`;
  try {
    const p = await invoke("load_preview", { session: s });
    if (token !== state.previewToken) return;
    state.selected.msgCount = p.total;
    renderTargets();
    if (!p.turns.length) { box.innerHTML = `<div class="err">No messages in this session.</div>`; return; }
    const note = p.total > p.turns.length ? `<div class="preview-note">Showing the last ${p.turns.length} of ${p.total} messages</div>` : "";
    box.innerHTML = note + p.turns.map((t) =>
      `<div class="msg ${t.role}"><div class="who">${t.role === "user" ? "You" : "Assistant"}</div><div class="body">${esc(t.text)}</div></div>`).join("");
    box.scrollTop = box.scrollHeight;
  } catch (e) {
    if (token !== state.previewToken) return;
    box.innerHTML = `<div class="err">Couldn't read this session: ${esc(String(e))}</div>`;
  }
}

function renderTargets() {
  const s = state.selected;
  if (!s) return;
  $("targets").innerHTML = ORDER.map((h) => {
    const i = state.info[h] || { installed: false, can_receive: true };
    const isSrc = h === s.harness;
    const usable = i.installed && (isSrc || i.can_receive);
    const why = !i.installed ? `${HARNESS[h].name} isn't installed` : (!isSrc && !i.can_receive) ? `${HARNESS[h].name} can't receive sessions` : "";
    return `<button class="target h-${h} ${state.target === h ? "on" : ""}" data-h="${h}" ${usable ? "" : "disabled"} title="${esc(why)}">
      <span class="dot"></span>${HARNESS[h].short || HARNESS[h].name}${isSrc ? ` <span class="src">current</span>` : ""}</button>`;
  }).join("");
  const t = HARNESS[state.target].name;
  const n = s.msgCount;
  $("note").textContent = state.target === s.harness
    ? (s.harness === "vscode"
        ? "Opens this workspace in VS Code — the chat is in its Chat history."
        : `Resumes this ${t} session where you left off.`)
    : `Creates a new ${t} session${n ? ` from ${n} messages` : ""} and opens it. The original stays untouched.`;
  const lim = scopeN();
  if (state.target !== s.harness && n && lim && lim < n) {
    $("note").textContent = `Creates a new ${t} session from the last ${lim} of ${n} messages and opens it. The original stays untouched.`;
  }
  const converting = state.target !== s.harness;
  $("scope-wrap").hidden = !converting;
  $("go").textContent = state.busy ? "Opening…" : (state.target === "vscode" ? "Open in VS Code" : "Open in Terminal");
  $("delete").hidden = s.harness === "vscode"; // VS Code keeps its own chat index
  $("go").disabled = state.busy || !(state.info[state.target]?.installed);
}

function showStatus(html, kind) {
  const el = $("status");
  el.className = `status ${kind}`;
  el.innerHTML = html;
  el.hidden = false;
}
function hideStatus() { $("status").hidden = true; }

async function go() {
  const s = state.selected;
  if (!s || state.busy) return;
  state.busy = true; renderTargets(); hideStatus();
  try {
    const terminal = $("terminal").value || "terminal";
    const o = await invoke("continue_session", { session: s, target: state.target, terminal, lastN: scopeN() });
    const copy = `<button id="copy">Copy command</button>`;
    showStatus(`✓ Opened in ${o.target === "vscode" ? "VS Code" : HARNESS[o.target].name}${o.converted ? ` (${o.turns} messages carried over)` : ""}. ${copy}`, "ok");
    $("copy").onclick = async () => { await navigator.clipboard.writeText(o.command); $("copy").textContent = "Copied"; };
    // The converted session now exists on disk: refresh so it shows up in the list.
    if (o.converted) setTimeout(() => loadSessions({ keepSelection: true }), 600);
  } catch (e) {
    showStatus(`✗ ${esc(String(e))}`, "err");
  } finally {
    state.busy = false; renderTargets();
  }
}

function scopeN() {
  const v = $("scope").value;
  return v === "all" ? null : Number(v);
}

/* ---------- delete ---------- */
let modalResolve = null;
function confirmDelete(s) {
  $("m-body").innerHTML = `<b>${esc(s.title || "(untitled)")}</b><br>This removes it from ${HARNESS[s.harness].name}'s own history. It can't be undone.`;
  $("modal").hidden = false;
  $("m-cancel").focus();
  return new Promise((res) => { modalResolve = res; });
}
function closeModal(ok) { $("modal").hidden = true; if (modalResolve) { modalResolve(ok); modalResolve = null; } }
$("m-cancel").onclick = () => closeModal(false);
$("m-ok").onclick = () => closeModal(true);
$("modal").addEventListener("click", (e) => { if (e.target === $("modal")) closeModal(false); });

async function removeSelected() {
  const s = state.selected;
  if (!s || state.busy) return;
  if (!(await confirmDelete(s))) return;
  state.busy = true; renderTargets(); hideStatus();
  try {
    await invoke("delete_session", { session: s });
    const i = state.visible.findIndex((x) => key(x) === key(s));
    state.sessions = state.sessions.filter((x) => key(x) !== key(s));
    renderChips(); renderList();
    const next = state.visible[Math.min(i, state.visible.length - 1)];
    if (next) select(next, { scroll: true });
    else { state.selected = null; $("detail").hidden = true; $("empty").hidden = false; }
  } catch (e) {
    showStatus(`✗ Couldn't delete: ${esc(String(e))}`, "err");
  } finally {
    state.busy = false; if (state.selected) renderTargets();
  }
}
$("delete").addEventListener("click", removeSelected);

/* ---------- settings ---------- */
const sm = { view: null, rows: {}, checkTimers: {} };

function sourceTag(info) {
  if (info.source === "custom") return `<span class="tag custom">Custom</span>`;
  if (info.source === "env") return `<span class="tag env">From $${esc(info.env_var)}</span>`;
  return `<span class="tag">Default</span>`;
}

function renderSettingsRows() {
  const counts = {};
  for (const s of state.sessions) counts[s.harness] = (counts[s.harness] || 0) + 1;
  $("s-rows").innerHTML = sm.view.dirs.map((d) => {
    const cli = sm.view.clis.find((c) => c.harness === d.harness);
    const cliText = cli?.path ? `<b>${d.harness === "vscode" ? "App" : "CLI"}:</b> ${esc(cli.path)}` : `<b>${d.harness === "vscode" ? "App" : "CLI"}:</b> not found${d.harness === "vscode" ? "" : " on your PATH"}`;
    const n = counts[d.harness] || 0;
    const found = d.exists ? `<span class="s-state ok" data-state="${d.harness}">✓ folder found · ${n} session${n === 1 ? "" : "s"}</span>`
                           : `<span class="s-state warn" data-state="${d.harness}">⚠ folder not found</span>`;
    return `<div class="s-row" data-h="${d.harness}">
      <div class="s-top">${badge(d.harness)}<span class="s-name">${esc(d.name)}</span>${sourceTag(d)}${found}</div>
      <div class="s-path">
        <input type="text" spellcheck="false" autocomplete="off" value="${esc(d.effective_path)}" data-h="${d.harness}" aria-label="${esc(d.name)} folder">
        <button class="btn" data-act="choose" data-h="${d.harness}">Choose…</button>
        <button class="btn" data-act="reveal" data-h="${d.harness}" ${d.exists ? "" : "disabled"}>Show in Finder</button>
        <button class="btn" data-act="reset" data-h="${d.harness}">Reset</button>
      </div>
      <div class="s-meta">${esc(d.what)}. ${cliText}</div>
    </div>`;
  }).join("");
  $("s-file").textContent = `Saved in ${sm.view.settings_file}`;
}

function settingsDirty() {
  return sm.view.dirs.some((d) => (sm.rows[d.harness] ?? d.effective_path) !== d.effective_path);
}
function updateSaveState() { $("s-save").disabled = !settingsDirty(); }

function setStateLabel(h, kind, text) {
  const el = document.querySelector(`.s-state[data-state="${h}"]`);
  if (el) { el.className = `s-state ${kind}`; el.textContent = text; }
}

function liveCheck(h) {
  clearTimeout(sm.checkTimers[h]);
  sm.checkTimers[h] = setTimeout(async () => {
    const d = sm.view.dirs.find((x) => x.harness === h);
    const value = sm.rows[h];
    if (value === d.effective_path) { setStateLabel(h, d.exists ? "ok" : "warn", d.exists ? "✓ folder found" : "⚠ folder not found"); return; }
    const r = await invoke("check_dir", { path: value });
    if (sm.rows[h] !== value) return; // stale
    if (r.error) setStateLabel(h, "bad", `✗ ${r.error}`);
    else setStateLabel(h, r.exists ? "ok" : "warn", r.exists ? "✓ folder found (not saved yet)" : "⚠ folder not found (you can still save it)");
  }, 200);
}

async function openSettings() {
  $("s-error").hidden = true;
  sm.view = await invoke("get_settings");
  sm.rows = Object.fromEntries(sm.view.dirs.map((d) => [d.harness, d.effective_path]));
  renderSettingsRows();
  updateSaveState();
  $("settings").hidden = false;
  $("s-cancel").focus();
}
function closeSettings() { $("settings").hidden = true; }

$("settings-btn").addEventListener("click", openSettings);
$("s-cancel").addEventListener("click", closeSettings);
$("settings").addEventListener("click", (e) => { if (e.target === $("settings")) closeSettings(); });
$("s-rows").addEventListener("input", (e) => {
  const h = e.target.dataset?.h;
  if (!h) return;
  sm.rows[h] = e.target.value;
  updateSaveState(); liveCheck(h);
});
$("s-rows").addEventListener("click", async (e) => {
  const b = e.target.closest("button[data-act]");
  if (!b) return;
  const h = b.dataset.h, d = sm.view.dirs.find((x) => x.harness === h);
  const input = document.querySelector(`.s-path input[data-h="${h}"]`);
  if (b.dataset.act === "reset") {
    sm.rows[h] = d.fallback_path; input.value = d.fallback_path;
    updateSaveState(); liveCheck(h);
  } else if (b.dataset.act === "reveal") {
    try { await invoke("reveal_path", { path: sm.rows[h] }); } catch (err) { $("s-error").textContent = String(err); $("s-error").hidden = false; }
  } else if (b.dataset.act === "choose") {
    const picked = await window.__TAURI__.dialog.open({
      directory: true, multiple: false, title: `Choose the ${d.name} folder`,
      defaultPath: sm.rows[h] || d.effective_path,
    });
    if (picked) { sm.rows[h] = picked; input.value = picked; updateSaveState(); liveCheck(h); }
  }
});
$("s-save").addEventListener("click", async () => {
  $("s-error").hidden = true;
  const dirs = {};
  for (const d of sm.view.dirs) {
    const v = (sm.rows[d.harness] ?? d.effective_path).trim();
    if (v === d.effective_path) dirs[d.harness] = d.custom;            // untouched: keep what was saved
    else dirs[d.harness] = v === d.fallback_path ? null : v;           // back to env/default, or a new custom folder
  }
  $("s-save").disabled = true;
  try {
    sm.view = await invoke("save_settings", { dirs });
    closeSettings();
    await loadSessions({ keepSelection: true });
    const info = await invoke("harness_info");
    state.info = Object.fromEntries(info.map((i) => [i.harness, i]));
    if (state.selected) renderTargets();
  } catch (err) {
    $("s-error").textContent = `✗ ${String(err)}`; $("s-error").hidden = false; updateSaveState();
  }
});

/* ---------- data ---------- */
async function loadSessions({ keepSelection = false } = {}) {
  $("refresh").classList.add("spin");
  try {
    state.sessions = await invoke("list_sessions");
    renderChips(); renderList();
    if (keepSelection && state.selected) {
      const again = state.sessions.find((s) => key(s) === key(state.selected));
      if (again) state.selected = Object.assign(again, { msgCount: state.selected.msgCount });
    }
  } catch (e) {
    $("list").innerHTML = `<div class="no-results">Couldn't scan sessions: ${esc(String(e))}</div>`;
  } finally {
    $("refresh").classList.remove("spin");
  }
}

async function init() {
  const [info, terms] = await Promise.all([invoke("harness_info"), invoke("terminal_list")]);
  state.info = Object.fromEntries(info.map((i) => [i.harness, i]));
  state.terminals = terms;
  const sel = $("terminal");
  sel.innerHTML = terms.map((t) => `<option value="${t.id}">${t.name}</option>`).join("");
  sel.value = localStorage.getItem("handoff.terminal") || terms[0]?.id || "terminal";
  if (!sel.value) sel.value = terms[0]?.id;
  sel.hidden = terms.length < 2;
  sel.onchange = () => localStorage.setItem("handoff.terminal", sel.value);
  $("scope").value = localStorage.getItem("handoff.scope") || "all";
  $("scope").onchange = () => { localStorage.setItem("handoff.scope", $("scope").value); renderTargets(); };
  await loadSessions();
}

/* ---------- events ---------- */
$("list").addEventListener("click", (e) => {
  const row = e.target.closest(".row");
  if (!row) return;
  const s = state.visible.find((x) => key(x) === row.dataset.k);
  if (s) select(s);
});
$("list").addEventListener("dblclick", (e) => { if (e.target.closest(".row")) go(); });
$("chips").addEventListener("click", (e) => {
  const c = e.target.closest(".chip");
  if (!c) return;
  state.filter = c.dataset.f; renderChips(); renderList();
});
$("targets").addEventListener("click", (e) => {
  const b = e.target.closest(".target");
  if (!b || b.disabled) return;
  state.target = b.dataset.h; hideStatus();
  if (state.selected?.harness === "vscode" && b.dataset.h !== "vscode") localStorage.setItem("handoff.vscodeTarget", b.dataset.h);
  renderTargets();
});
$("search").addEventListener("input", (e) => { state.query = e.target.value; renderList(); });
$("go").addEventListener("click", go);
$("refresh").addEventListener("click", () => loadSessions({ keepSelection: true }));
window.addEventListener("focus", () => { if (!state.busy) loadSessions({ keepSelection: true }); });

document.addEventListener("keydown", (e) => {
  if (!$("settings").hidden) { if (e.key === "Escape") { e.preventDefault(); closeSettings(); } return; }
  if (!$("modal").hidden) { if (e.key === "Escape") { e.preventDefault(); closeModal(false); } return; }
  if (e.key === "," && e.metaKey) { e.preventDefault(); openSettings(); return; }
  if (e.key === "Backspace" && e.metaKey && state.selected && state.selected.harness !== "vscode") { e.preventDefault(); removeSelected(); return; }
  const inSearch = document.activeElement === $("search");
  if (e.key === "/" && !inSearch) { e.preventDefault(); $("search").focus(); return; }
  if (e.key === "Escape") { if (inSearch || state.query) { $("search").value = ""; state.query = ""; renderList(); $("search").blur(); } return; }
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    if (!state.visible.length) return;
    e.preventDefault();
    const i = state.selected ? state.visible.findIndex((s) => key(s) === key(state.selected)) : -1;
    const n = Math.max(0, Math.min(state.visible.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)));
    select(state.visible[n], { scroll: true });
    return;
  }
  if (e.key === "Enter" && state.selected && e.target.tagName !== "BUTTON" && e.target.tagName !== "SELECT") { e.preventDefault(); go(); }
});

init();
