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
  if (!$("modal").hidden) { if (e.key === "Escape") { e.preventDefault(); closeModal(false); } return; }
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
