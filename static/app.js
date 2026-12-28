// Oberfläche: Fensterraster, Bedienung, Anmeldung (Controller), Quellen, Analyse-Protokoll.
"use strict";

const MAX_TILES = 6;
const $ = (s, r) => (r || document).querySelector(s);

// Einfache Symbole (eigene Zeichnungen, keine Emojis als UI-Icons)
const ICONS = {
  play: '<path d="M7 5v14l12-7z"/>',
  stop: '<rect x="6" y="6" width="12" height="12" rx="1"/>',
  volume: '<path d="M4 9h4l5-4v14l-5-4H4z"/><path d="M16 8.5a5 5 0 0 1 0 7M18.5 6a8.5 8.5 0 0 1 0 12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>',
  muted: '<path d="M4 9h4l5-4v14l-5-4H4z"/><path d="M16 9l6 6M22 9l-6 6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>',
  info: '<circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2"/><path d="M12 11v6M12 7.5v.5" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"/>',
  fullscreen: '<path d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>',
  x: '<path d="M6 6l12 12M18 6L6 18" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/>',
  eye: '<path d="M2 12s3.6-6.5 10-6.5S22 12 22 12s-3.6 6.5-10 6.5S2 12 2 12z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/><circle cx="12" cy="12" r="3"/>',
  eyeoff: '<path d="M2 12s3.6-6.5 10-6.5S22 12 22 12s-3.6 6.5-10 6.5S2 12 2 12z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/><circle cx="12" cy="12" r="3"/><path d="M4 20L20 4" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>',
  help: '<circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2"/><path d="M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .8-1 1.5v.7" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/><circle cx="12" cy="17" r="1.2"/>',
};
function setIcon(el, name) {
  // nur feste, eigene SVG-Pfade aus ICONS
  el.innerHTML = `<svg viewBox="0 0 24 24" width="18" height="18" fill="currentColor" aria-hidden="true">${ICONS[name] || ""}</svg>`;
}
function applyIcons(root) { (root || document).querySelectorAll("[data-icon]").forEach(el => setIcon(el, el.dataset.icon)); }

const App = {
  mode: "helper",
  helperUrl: location.origin,
  user: null,
  sources: [],
  players: [],
  count: 4,
  helperOk: false,
  vlcMode: false, // Controller-Seite auf einem System ohne Helfer-Paket: ▶ öffnet VLC
  log: [],
  pendingEvents: [],
  layoutTimer: null,
};

// ---------- Hilfsfunktionen ----------
async function api(path, opts) {
  opts = opts || {};
  // relativ, weil die Seite hinter einem Proxy unter einem Unterpfad liegen kann
  const r = await fetch("." + path, {
    method: opts.method || "GET",
    headers: opts.body !== undefined ? { "content-type": "application/json" } : {},
    body: opts.body !== undefined ? JSON.stringify(opts.body) : undefined,
    credentials: "same-origin",
  });
  let data = null;
  try { data = await r.json(); } catch (_) { /* leer */ }
  if (!r.ok) {
    const err = new Error((data && data.error) || r.statusText);
    err.status = r.status;
    err.code = data && data.error;
    throw err;
  }
  return data;
}

function helperWsUrl() {
  const u = new URL(App.helperUrl);
  return (u.protocol === "https:" ? "wss://" : "ws://") + u.host + "/ws";
}

function fmtTime(ts) {
  const d = new Date(ts);
  return d.toLocaleTimeString(currentLang(), { hour12: false }) + "." + String(d.getMilliseconds()).padStart(3, "0");
}

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

// ---------- Hilfe (F1) ----------
function helpInfo() {
  return {
    version: App.version, mode: App.mode, user: App.user && App.user.name,
    helperOk: App.helperOk, helperVersion: App.helperVersion, helperUrl: App.helperUrl,
  };
}
function toggleHelp() {
  if (Help.isOpen()) Help.close(); else Help.open(helpInfo());
}
document.addEventListener("keydown", e => {
  if (e.key === "F1") { e.preventDefault(); toggleHelp(); }
  else if (e.key === "Escape" && Help.isOpen()) { e.preventDefault(); Help.close(); }
});

// ---------- Start ----------
async function boot() {
  applyI18n();
  applyIcons();
  $("#btn-help").onclick = toggleHelp;
  $("#btn-lang").textContent = currentLang().toUpperCase();
  $("#btn-lang").onclick = () => {
    localStorage.setItem("sa_lang", currentLang() === "de" ? "en" : "de");
    location.reload();
  };
  let cfg = { mode: "helper" };
  try { cfg = await api("/api/config"); } catch (_) { /* Helfer-Modus */ }
  App.mode = cfg.mode;
  App.version = cfg.version;
  if (cfg.mode === "controller") {
    App.helperUrl = (cfg.helper_url || "http://127.0.0.1:8765").replace(/\/+$/, "");
    const st = await api("/api/auth/status").catch(() => ({}));
    if (!st.user) { showLogin(); return; }
    App.user = st.user;
    if (st.user.must_change_password) { showPwChange(); return; }
  }
  await afterLogin();
}

async function afterLogin() {
  $("#modal-login").classList.add("hidden");
  $("#modal-pw").classList.add("hidden");
  if (App.mode === "controller") {
    $("#user-name").textContent = App.user ? App.user.name : "";
    $("#btn-logout").classList.remove("hidden");
    $("#btn-logout").onclick = async () => { await api("/api/auth/logout", { method: "POST", body: {} }).catch(() => {}); location.reload(); };
    if (App.user && App.user.admin) {
      $("#btn-sources").classList.remove("hidden");
      $("#btn-sources").onclick = openSources;
    }
    App.sources = await api("/api/sources").catch(() => []);
    fillSourceList();
    setInterval(flushEvents, 2000);
  }
  App.vlcMode = App.mode === "controller" && !Vlc.helperPlatform(navigator.userAgent);
  document.body.classList.toggle("vlcmode", App.vlcMode);
  buildUi(await loadLayout());
  if (App.vlcMode) {
    showVlcBanner();
  } else {
    checkHelper();
    setInterval(checkHelper, 10000);
  }
  requestAnimationFrame(animate);
}

// Augensymbol: Passwort im Klartext zeigen oder wieder verbergen
function setPwVisible(btn, show) {
  $("#" + btn.dataset.for).type = show ? "text" : "password";
  btn.title = t(show ? "pw.hide" : "pw.show");
  btn.setAttribute("aria-label", btn.title);
  setIcon(btn, show ? "eyeoff" : "eye");
}
function initPwEyes(form) {
  form.querySelectorAll(".pw-eye").forEach(btn => {
    btn.onclick = () => setPwVisible(btn, $("#" + btn.dataset.for).type === "password");
  });
}
// Vor dem Absenden verbergen, damit der Browser das Feld als Passwort behandelt (Passwortmanager, Verlauf)
function hidePasswords(form) { form.querySelectorAll(".pw-eye").forEach(btn => setPwVisible(btn, false)); }

function showLogin() {
  $("#modal-login").classList.remove("hidden");
  $("#login-user").focus();
  initPwEyes($("#login-form"));
  $("#login-form").onsubmit = async e => {
    e.preventDefault();
    hidePasswords(e.target);
    $("#login-err").textContent = "";
    try {
      const r = await api("/api/auth/login", { method: "POST", body: { username: $("#login-user").value, password: $("#login-pass").value } });
      App.user = r.user;
      if (r.user && r.user.must_change_password) { $("#modal-login").classList.add("hidden"); showPwChange(); return; }
      await afterLogin();
    } catch (err) {
      $("#login-err").textContent = t("err." + err.code) !== "err." + err.code ? t("err." + err.code) : err.message;
    }
  };
}

function showPwChange() {
  $("#modal-pw").classList.remove("hidden");
  $("#pw-old").focus();
  initPwEyes($("#pw-form"));
  $("#pw-form").onsubmit = async e => {
    e.preventDefault();
    $("#pw-err").textContent = "";
    if ($("#pw-new").value !== $("#pw-new2").value) {
      $("#pw-err").textContent = t("err.password_mismatch");
      $("#pw-new2").focus();
      return;
    }
    hidePasswords(e.target);
    try {
      await api("/api/auth/password", { method: "POST", body: { old: $("#pw-old").value, new: $("#pw-new").value } });
      App.user.must_change_password = false;
      await afterLogin();
    } catch (err) {
      $("#pw-err").textContent = t("err." + err.code) !== "err." + err.code ? t("err." + err.code) : err.message;
    }
  };
}

// ---------- Browser-Erweiterung (optional) ----------
// Ist die StreamAnalyzer-Erweiterung installiert und dieser Controller dort zugelassen, setzt ihr
// Brückenskript data-sa-extension und beantwortet "status"/"start" über postMessage.
const Ext = { seq: 0, pending: new Map(), autoTried: false, missing: false };
window.addEventListener("message", ev => {
  if (ev.source !== window || ev.origin !== location.origin || !ev.data) return;
  if (ev.data.sa === "ext-res" && Ext.pending.has(ev.data.id)) {
    Ext.pending.get(ev.data.id)(ev.data.result || { ok: false });
    Ext.pending.delete(ev.data.id);
  } else if (ev.data.sa === "ext-hello" && !App.helperOk && App.mode === "controller" && !App.vlcMode) {
    checkHelper();
  }
});
function hasExtension() { return !!document.documentElement.dataset.saExtension; }
function extCall(cmd, timeoutMs = 15000) {
  return new Promise(resolve => {
    const id = ++Ext.seq;
    Ext.pending.set(id, resolve);
    window.postMessage({ sa: "ext-req", id, cmd }, location.origin);
    setTimeout(() => {
      if (Ext.pending.delete(id)) resolve({ ok: false, error: "timeout" });
    }, timeoutMs);
  });
}
async function startViaExtension() {
  const r = await extCall("start");
  Ext.missing = r.error === "not_installed";
  if (!r.ok) throw new Error(Ext.missing ? "not_installed" : t("helper.startfailed"));
  await checkHelper();
}

// ---------- Helfer ohne Erweiterung starten ----------
// Das Paket meldet die Adresse streamanalyzer: beim System an. Der Browser fragt beim ersten Mal nach; mit
// „immer erlauben“ startet der Helfer danach ohne Rückfrage. Ob es geklappt hat, zeigt nur die Abfrage des Helfers.
const START_URL = "streamanalyzer:start";
const sleep = ms => new Promise(r => setTimeout(r, ms));
async function startViaUrl(waitMs) {
  location.href = START_URL; // verlässt die Seite nicht
  for (const end = Date.now() + waitMs; Date.now() < end;) {
    await sleep(1000);
    if (await helperAnswers()) { await checkHelper(); return true; }
  }
  return false;
}

// ---------- VLC (Systeme ohne Helfer-Paket, sonst als Alternative) ----------
function vlcLink() {
  const a = el("a", "", t("vlc.download"));
  a.href = Vlc.DOWNLOAD_URL;
  a.target = "_blank";
  a.rel = "noopener noreferrer";
  return a;
}
function showVlcBanner() {
  $("#helper-state").textContent = t("vlc.mode");
  $("#helper-state").className = "pill ok";
  if (localStorage.getItem("sa_vlc_ok")) return;
  const b = $("#banner");
  const ok = el("button", "primary", t("vlc.installed"));
  ok.onclick = () => { localStorage.setItem("sa_vlc_ok", "1"); b.classList.add("hidden"); };
  b.replaceChildren(el("span", "", t("vlc.install")), vlcLink(), ok);
  b.classList.remove("hidden");
}
function openInVlc(p, s) {
  p.stop(true); // VLC empfängt selbst; SRT- und RTSP-Quellen erlauben oft nur einen Empfänger
  p.url = s.url;
  p.name = s.name;
  p.vlc = null;
  try {
    p.vlc = Vlc.open(s.url, s.name);
    p.setState("stopped");
  } catch (e) {
    p.setState("error", e.code === "vlc_unsupported" ? t("vlc.unsupported") : e.message);
  }
  saveLayout();
}
function renderVlcHint(p, box) {
  const parts = [el("div", "", t("vlc.opened")), el("code", "", p.vlc)];
  const note = Vlc.note(p.vlc, navigator.userAgent);
  if (note) parts.push(el("div", "muted", t(note)));
  box.replaceChildren(...parts);
}

// ---------- Helfer ----------
function helloFromHelper() { return fetch(App.helperUrl + "/api/hello", { cache: "no-store" }).then(r => r.json()); }
function helperAnswers() { return helloFromHelper().then(() => true, () => false); }

async function checkHelper() {
  const pill = $("#helper-state");
  const banner = $("#banner");
  try {
    const h = await helloFromHelper();
    localStorage.setItem("sa_helper_seen", "1"); // auf diesem PC installiert
    sessionStorage.removeItem("sa_url_tried");
    if (!h.allowed) throw Object.assign(new Error("not allowed"), { notAllowed: true });
    App.helperOk = true;
    App.helperVersion = h.version;
    pill.textContent = t("helper.ok") + " · " + h.version;
    pill.className = "pill ok";
    banner.classList.add("hidden");
  } catch (e) {
    App.helperOk = false;
    pill.textContent = t("helper.missing");
    pill.className = "pill bad";
    if (App.mode !== "controller") return;
    if (!e.notAllowed) {
      // Einmal von selbst starten, danach per Knopf. Fehlt der Helfer noch, bei jeder Prüfung erneut:
      // So startet er gleich nach der Installation.
      if (hasExtension()) {
        if (!Ext.autoTried || Ext.missing) {
          Ext.autoTried = true;
          try { await startViaExtension(); return; } catch (_) { /* Banner zeigen */ }
        }
      } else if (localStorage.getItem("sa_helper_seen") && !sessionStorage.getItem("sa_url_tried")) {
        // Nur wenn er hier schon lief, und je Tab nur einmal: Der Browser fragt sonst bei jedem Laden nach
        sessionStorage.setItem("sa_url_tried", "1");
        startViaUrl(10000);
      }
    }
    showHelperBanner(!!e.notAllowed);
  }
}

const RELEASES_URL = "https://github.com/Traxpoint/streamanalyzer/releases";
// Installationspakete aus den Downloads des Controllers
const PACKAGES = [
  { suffix: "+ubuntu24.04_amd64.deb", label: "Ubuntu 24.04", also: "TUXEDO OS 24.04, Linux Mint 22", ua: /Ubuntu/ },
  { suffix: "+deb13_amd64.deb", label: "Debian 13", also: "", ua: /Debian/ },
];

// Das Band wird alle 10 s geprüft, aber nur bei einem neuen Zustand neu aufgebaut: Sonst gingen eine
// aufgeklappte Installation oder Meldungen verloren.
async function showHelperBanner(notAllowed) {
  const b = $("#banner");
  const viaExt = hasExtension() && !Ext.missing;
  const kind = notAllowed ? "allow" : viaExt ? "ext" : hasExtension() ? "ext-install" : "url";
  if (b.dataset.kind === kind && !b.classList.contains("hidden")) return;
  b.dataset.kind = kind;
  b.replaceChildren();
  b.classList.remove("hidden");
  if (notAllowed) {
    const btn = el("button", "primary", t("helper.allow"));
    btn.onclick = () => window.open(App.helperUrl + "/pair?origin=" + encodeURIComponent(location.origin), "_blank", "noopener");
    b.append(el("span", "", t("helper.notallowed")), btn);
    return;
  }
  const seen = !!localStorage.getItem("sa_helper_seen");
  const msg = el("span", "err", "");
  msg.setAttribute("role", "status");
  const start = el("button", "primary", t("helper.startbtn"));
  if (viaExt) {
    start.onclick = async () => {
      start.disabled = true;
      msg.textContent = "";
      try { await startViaExtension(); } catch (err) { msg.textContent = Ext.missing ? "" : err.message; if (Ext.missing) showHelperBanner(false); }
      start.disabled = false;
    };
    b.append(el("span", "", t("helper.ext")), start, msg);
    return;
  }
  const box = await installBox();
  if (b.dataset.kind !== kind) return; // Zustand hat sich inzwischen geändert
  if (kind === "ext-install") {
    // Die Erweiterung merkt selbst, sobald das Paket installiert ist
    b.append(el("span", "", t("helper.install")), box, el("span", "muted", t("helper.waiting")));
    return;
  }
  const install = el("button", "tb", t("helper.installbtn"));
  install.setAttribute("aria-expanded", String(!seen));
  const showBox = on => { box.classList.toggle("hidden", !on); install.setAttribute("aria-expanded", String(on)); };
  install.onclick = () => showBox(box.classList.contains("hidden"));
  showBox(!seen);
  start.onclick = async () => {
    start.disabled = true;
    msg.textContent = t("helper.starting");
    msg.className = "muted";
    const ok = await startViaUrl(15000);
    msg.className = "err";
    msg.textContent = ok ? "" : t("helper.startfailed");
    if (!ok) showBox(true);
    start.disabled = false;
  };
  b.append(el("span", "", t(seen ? "helper.stopped" : "helper.install")), start, install, msg, box);
}

// Installation in zwei Schritten: Paket laden, Befehl ausführen
async function installBox() {
  const box = el("div", "install");
  const files = (await api("/api/downloads").catch(() => [])).map(f => f.name);
  const link = (name, cls, text) => {
    const a = el("a", cls, text || name);
    a.href = "./downloads/" + encodeURIComponent(name);
    return a;
  };
  const pkgs = PACKAGES.map(p => ({ ...p, file: files.find(f => f.endsWith(p.suffix)) })).filter(p => p.file);
  pkgs.sort((x, y) => y.ua.test(navigator.userAgent) - x.ua.test(navigator.userAgent));
  const step1 = el("div", "step", t("helper.step1") + " ");
  const step2 = el("div", "step hidden", t("helper.step2") + " ");
  const code = el("code");
  const copy = el("button", "tb", t("helper.copy"));
  copy.onclick = () => navigator.clipboard.writeText(code.textContent).then(() => { copy.textContent = t("helper.copied"); }, () => {});
  step2.append(code, copy);
  for (const p of pkgs) {
    const a = link(p.file, "tb", p.label);
    a.title = p.also ? p.label + ", " + p.also : p.label;
    a.addEventListener("click", () => {
      code.textContent = `sudo apt install "$(xdg-user-dir DOWNLOAD)/${p.file}"`;
      copy.textContent = t("helper.copy");
      step2.classList.remove("hidden");
    });
    step1.append(a);
  }
  if (!pkgs.length) {
    const a = el("a", "", RELEASES_URL);
    a.href = RELEASES_URL;
    a.target = "_blank";
    a.rel = "noopener noreferrer";
    step1.append(a);
  }
  box.append(step1, step2);
  if (!hasExtension()) box.append(el("div", "step", t("helper.step3")));
  const more = el("div", "muted", "");
  const rest = files.filter(f => !pkgs.some(p => p.file === f));
  if (rest.length) {
    more.append(t("helper.morefiles") + " ");
    rest.forEach(f => more.append(link(f), " "));
  }
  more.append(t("helper.vlchint") + " ", vlcLink());
  box.append(more);
  if (!hasExtension()) box.append(el("div", "muted", t("helper.exthint")));
  return box;
}

// ---------- Layout ----------
async function loadLayout() {
  if (App.mode === "controller") {
    try { return await api("/api/layout"); } catch (_) { return {}; }
  }
  try { return JSON.parse(localStorage.getItem("sa_layout") || "{}"); } catch (_) { return {}; }
}

function saveLayout() {
  clearTimeout(App.layoutTimer);
  App.layoutTimer = setTimeout(() => {
    const l = {
      count: App.count,
      tiles: App.players.map(p => ({ url: p.want || p.url ? p.url : "", name: p.name || "", volume: p.volume, muted: p.muted })),
    };
    if (App.mode === "controller") api("/api/layout", { method: "PUT", body: l }).catch(() => {});
    else localStorage.setItem("sa_layout", JSON.stringify(l));
  }, 500);
}

function buildUi(layout) {
  const grid = $("#grid");
  const tpl = $("#tpl-tile");
  for (let i = 0; i < MAX_TILES; i++) {
    const node = tpl.content.firstElementChild.cloneNode(true);
    applyI18n(node);
    applyIcons(node);
    grid.append(node);
    const p = new Player(i, node, {
      helperWs: helperWsUrl,
      onAlert: onAlert,
      onChange: renderTile,
    });
    const saved = (layout.tiles || [])[i] || {};
    p.volume = typeof saved.volume === "number" ? saved.volume : 1;
    if (typeof saved.muted === "boolean") p.muted = saved.muted;
    p.url = saved.url || "";
    p.name = saved.name || "";
    wireTile(p, node);
    App.players.push(p);
    renderTile(p);
  }
  setCount([1, 2, 4, 6].includes(layout.count) ? layout.count : 4);
  document.querySelectorAll(".lay").forEach(b => { b.onclick = () => { setCount(+b.dataset.count); saveLayout(); }; });
  new ResizeObserver(() => App.players.forEach(p => p.resize())).observe(grid);
  // Gespeicherte Quellen starten nach der ersten Nutzeraktion (Audio braucht eine Geste)
  if (!App.vlcMode) App.players.forEach(p => { if (p.url && p.index < App.count) p.start(p.url, p.name); });
  setupLog();
}

function setCount(n) {
  App.count = n;
  const grid = $("#grid");
  grid.className = "grid c" + n;
  App.players.forEach(p => {
    const vis = p.index < n;
    p.root.classList.toggle("hidden", !vis);
    if (!vis && p.want) p.stop();
  });
  document.querySelectorAll(".lay").forEach(b => b.classList.toggle("active", +b.dataset.count === n));
  requestAnimationFrame(() => App.players.forEach(p => p.resize()));
}

function sourceByInput(v) {
  const s = App.sources.find(x => x.name === v || x.url === v);
  return s ? { url: s.url, name: s.name } : { url: v, name: v };
}

function wireTile(p, node) {
  const src = $(".src", node);
  src.placeholder = t("src.placeholder");
  src.value = p.name || p.url;
  $(".controls", node).onsubmit = e => {
    e.preventDefault();
    const s = sourceByInput(src.value.trim());
    if (!s.url) return;
    if (App.vlcMode) { openInVlc(p, s); return; }
    p.vlc = null;
    p.start(s.url, s.name);
    saveLayout();
  };
  $(".vlc", node).onclick = () => {
    const s = sourceByInput(src.value.trim());
    if (s.url) openInVlc(p, s); else src.focus();
  };
  $(".stop", node).onclick = () => { p.stop(); saveLayout(); };
  $(".mute", node).onclick = () => { p.toggleMute(); saveLayout(); };
  const vol = $(".vol", node);
  vol.value = Math.round(p.volume * 100);
  vol.oninput = () => { p.setVolume(vol.value / 100); };
  vol.onchange = saveLayout;
  $(".inf", node).onclick = () => { $(".info", node).classList.toggle("hidden"); renderTile(p); };
  $(".fs", node).onclick = () => {
    if (document.fullscreenElement) document.exitFullscreen();
    else if (node.requestFullscreen) node.requestFullscreen();
    else if (node.webkitRequestFullscreen) node.webkitRequestFullscreen();
  };
  node.addEventListener("dblclick", e => { if (e.target.tagName === "CANVAS") $(".fs", node).click(); });
  node.addEventListener("keydown", e => {
    if (e.target.tagName === "INPUT" && e.target.type !== "range") return;
    if (e.key === "m" || e.key === "M") { p.toggleMute(); saveLayout(); }
  });
}

function stateText(p) {
  return {
    empty: t("tile.empty"), connecting: t("tile.connecting"), playing: t("tile.playing"),
    error: t("tile.error"), ended: t("tile.ended"), stopped: t("tile.stopped"), reconnect: t("tile.reconnect"),
  }[p.state] || p.state;
}

function renderTile(p) {
  const n = p.root;
  $(".title", n).textContent = p.name && p.name !== p.url ? p.name : (p.url || "");
  const status = $(".status", n);
  const ph = $(".placeholder", n);
  const inVlc = !!p.vlc && p.state === "stopped";
  // Zustand + schwerste offene Auffälligkeit
  const open = openIssues(p);
  let cls = { playing: "ok", connecting: "busy", reconnect: "busy", error: "bad" }[p.state] || "idle";
  if (p.state === "playing" && open.some(a => a.level === "error")) cls = "bad";
  else if (p.state === "playing" && open.length) cls = "warn";
  status.className = "status pill " + cls;
  status.classList.toggle("hidden", App.vlcMode && !p.stateDetail);
  status.textContent = (inVlc ? "VLC" : stateText(p)) + (open.length ? " · " + open.map(a => a.code).join(", ") : "");
  ph.classList.toggle("vlc", inVlc);
  ph.classList.toggle("hidden", p.state === "playing");
  if (inVlc) renderVlcHint(p, ph);
  else ph.textContent = p.state === "playing" ? "" : (p.stateDetail || (App.vlcMode && p.url ? t("vlc.ready") : stateText(p)));
  setIcon($(".mute", n), p.muted || p.volume === 0 ? "muted" : "volume");
  $(".mute", n).classList.toggle("on", !(p.muted || p.volume === 0));
  $(".vol", n).value = Math.round((p.muted ? 0 : p.volume) * 100);
  const info = $(".info", n);
  if (!info.classList.contains("hidden")) renderInfo(p, info);
}

// Offene Zustände (start ohne end) aus den letzten Meldungen
function openIssues(p) {
  const m = new Map();
  for (const a of p.alerts) {
    if (a.phase === "start") m.set(a.code, a);
    else if (a.phase === "end") m.delete(a.code);
  }
  // Ereignisse der letzten 10 s zählen ebenfalls als offen
  const now = Date.now();
  for (const a of p.alerts) if (a.phase === "event" && now - a.ts < 10000 && !m.has(a.code)) m.set(a.code, a);
  return [...m.values()];
}

function renderInfo(p, box) {
  box.replaceChildren();
  const rows = [];
  const r = p.ready;
  if (r) {
    rows.push([t("info.format"), r.format_long || r.format]);
    const info = tr => (r.streams || []).find(s => s.index === tr.index) || {};
    if (r.video) {
      const s = info(r.video);
      rows.push([t("info.video"), [`${r.video.codec} ${r.video.width}×${r.video.height}`, s.bit_depth && `${s.bit_depth} bit`, s.hdr].filter(Boolean).join(" · ")]);
    }
    if (r.audio) rows.push([t("info.audio"), [r.audio.codec, info(r.audio).variant, `${r.audio.sample_rate} Hz`, `${r.audio.channels} ch`].filter(Boolean).join(" · ")]);
    const off = (r.streams || []).filter(s => s.unplayable).map(s => s.codec);
    if (off.length) rows.push([t("info.unplayable"), [...new Set(off)].join(", ")]);
    const vm = p.videoMode === "webcodecs" ? t("mode.webcodecs") + (p.videoHw === "prefer-hardware" ? " · HW" : "") : (p.videoMode ? t("mode.ffmpeg") + (p.videoMode.includes(":") ? " · " + p.videoMode.split(":")[1] : "") : "–");
    const am = p.audioMode === "webcodecs" ? t("mode.webcodecs") : (p.audioMode ? t("mode.ffmpeg") : "–");
    rows.push([t("info.decode"), `${vm} / ${am} · ${p.fps()} fps`]);
  }
  const s = p.stats;
  if (s) {
    rows.push([t("info.bitrate"), (s.bitrate_kbps / 1000).toFixed(2) + " Mbit/s"]);
    rows.push([t("info.gop"), s.gop_s ? s.gop_s.toFixed(2) + " s" : "–"]);
    rows.push([t("info.corrupt"), String(s.corrupt)]);
    rows.push([t("info.decerr"), String(s.decode_errors)]);
    rows.push([t("info.disc"), String(s.discontinuities)]);
    rows.push([t("info.dropped"), String(s.dropped)]);
  }
  if (p.tools) {
    rows.push([t("info.tools"), "FFmpeg" + (p.tools.tsduck ? " + TSDuck" : (p.tools.tsduck_installed ? "" : " · " + t("tools.tsduck.missing")))]);
  }
  const tbl = el("table");
  rows.forEach(([k, v]) => { const tr = el("tr"); tr.append(el("th", "", k), el("td", "", v)); tbl.append(tr); });
  box.append(tbl);
}

// ---------- Pegel und Messwerte (eine Schleife für alle Fenster) ----------
let lastInfo = 0;
function animate(ts) {
  App.players.forEach(p => {
    if (p.index >= App.count) return;
    const lv = p.meterLevels();
    p.meters.forEach((m, i) => { m.style.height = Math.round(lv[i] * 100) + "%"; m.className = lv[i] > 0.98 ? "clip" : (lv[i] > 0.85 ? "hot" : ""); });
  });
  if (ts - lastInfo > 1000) {
    lastInfo = ts;
    App.players.forEach(p => { if (p.index < App.count && p.state === "playing") renderTile(p); });
  }
  requestAnimationFrame(animate);
}

// ---------- Analyse-Protokoll ----------
const LEVELS = { info: 0, warn: 1, error: 2 };

// Zugangsdaten aus Adressen entfernen (Anzeige, CSV, Controller); wie alertlog::mask_url
function maskUrl(s) {
  const m = /^([^:/]+):\/\/([^/?#]*)(.*)$/.exec(s || "");
  if (!m) return s || "";
  const auth = /^(udp|rtp)$/i.test(m[1]) ? m[2] : m[2].replace(/^.+@/, "***@");
  return m[1] + "://" + auth + m[3].replace(/([?&][^=&]*(?:pass|pwd|secret|token|key|auth|sig|streamid)[^=&]*=)[^&]*/gi, "$1***");
}

function onAlert(p, a) {
  const source = maskUrl(p.url);
  const entry = Object.assign({}, a, { tile: maskUrl(p.name) || source, tileIndex: p.index + 1, source });
  App.log.push(entry);
  if (App.log.length > 5000) App.log.splice(0, App.log.length - 5000);
  if (App.mode === "controller") App.pendingEvents.push(entry);
  addLogRow(entry, true);
  // kurze Anzeige im Fenster
  const line = $(".alert-line", p.root);
  if (a.level !== "info") {
    line.textContent = fmtTime(a.ts) + " " + a.message;
    line.className = "alert-line show " + a.level;
    clearTimeout(p.alertTimer);
    p.alertTimer = setTimeout(() => { line.className = "alert-line"; }, 8000);
  }
  renderTile(p);
  const cnt = $("#log-count");
  if (a.level !== "info" && $("#logpanel").classList.contains("hidden")) {
    cnt.textContent = String(+cnt.textContent + 1);
    cnt.classList.remove("hidden");
  }
}

function addLogRow(e, prepend) {
  const min = LEVELS[$("#log-filter").value] || 0;
  if ((LEVELS[e.level] || 0) < min) return;
  const row = el("div", "log-row " + e.level);
  row.append(
    el("span", "time", fmtTime(e.ts)),
    el("span", "tile", e.tileIndex ? "#" + e.tileIndex + " " + (e.tile || "") : (e.tile || e.source || "")),
    el("span", "code", e.code + (e.phase && e.phase !== "event" ? " (" + e.phase + ")" : "")),
    el("span", "msg", e.message),
    el("span", "tool", e.tool || ""),
  );
  const list = $("#log-list");
  if (prepend) list.prepend(row); else list.append(row);
  while (list.childElementCount > 2000) list.lastElementChild.remove();
}

function renderLog() {
  $("#log-list").replaceChildren();
  [...App.log].reverse().forEach(e => addLogRow(e, false));
}

function setupLog() {
  $("#btn-log").onclick = () => {
    $("#logpanel").classList.toggle("hidden");
    $("#log-count").textContent = "0";
    $("#log-count").classList.add("hidden");
  };
  $("#log-close").onclick = () => $("#logpanel").classList.add("hidden");
  $("#log-filter").onchange = renderLog;
  $("#log-clear").onclick = () => { App.log = []; renderLog(); };
  $("#log-csv").onclick = exportCsv;
  $("#log-load").onclick = loadSavedLog;
}

async function loadSavedLog() {
  // Controller: zentrales Protokoll aller Nutzer; sonst das Protokoll des Helfers auf diesem PC
  let entries = [];
  try {
    if (App.mode === "controller") entries = (await api("/api/events")).events || [];
    else entries = await api("/api/log");
  } catch (_) { return; }
  App.log = entries.map(e => Object.assign({ tile: e.tile || e.source }, e));
  renderLog();
}

function csvField(v) {
  let s = v === undefined || v === null ? "" : String(v);
  if (/^[=+\-@\t\r]/.test(s)) s = "'" + s; // Formel-Schutz für Tabellenkalkulationen
  return '"' + s.replace(/"/g, '""') + '"';
}

function exportCsv() {
  const head = ["time", "level", "code", "phase", "message", "value", "tool", "tile", "source", "user"];
  const lines = [head.join(";")];
  App.log.forEach(e => lines.push([
    new Date(e.ts).toISOString(), e.level, e.code, e.phase, e.message, e.value, e.tool, e.tile, e.source, e.user,
  ].map(csvField).join(";")));
  const blob = new Blob(["\ufeff" + lines.join("\r\n")], { type: "text/csv;charset=utf-8" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = "stream-analyzer-" + new Date().toISOString().slice(0, 19).replace(/[:T]/g, "-") + ".csv";
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 5000);
}

async function flushEvents() {
  if (!App.pendingEvents.length) return;
  const batch = App.pendingEvents.splice(0, 200).map(e => ({
    ts: e.ts, level: e.level, code: e.code, phase: e.phase || "event", message: e.message,
    value: typeof e.value === "number" ? e.value : null, tool: e.tool || "", source: e.source || "", tile: e.tile || "",
  }));
  try {
    await api("/api/events", { method: "POST", body: batch });
  } catch (err) {
    if (err.status !== 400) App.pendingEvents.unshift(...batch); // später erneut
  }
}

// ---------- Quellen (Controller, nur Admins) ----------
function fillSourceList() {
  const dl = $("#source-list");
  dl.replaceChildren();
  App.sources.forEach(s => {
    const o = document.createElement("option");
    o.value = s.name;
    o.label = (s.group ? s.group + " · " : "") + s.url;
    dl.append(o);
  });
}

function openSources() {
  const rows = $("#src-rows");
  rows.replaceChildren();
  const addRow = s => {
    const tr = el("tr");
    ["name", "group", "url"].forEach(k => {
      const td = el("td");
      const inp = el("input");
      inp.value = s[k] || "";
      inp.dataset.k = k;
      inp.spellcheck = false;
      td.append(inp);
      tr.append(td);
    });
    tr.dataset.id = s.id || "";
    const del = el("button", "tb");
    del.type = "button";
    setIcon(del, "x");
    del.title = t("remove");
    del.onclick = () => tr.remove();
    const td = el("td");
    td.append(del);
    tr.append(td);
    rows.append(tr);
  };
  App.sources.forEach(addRow);
  $("#src-add").onclick = () => addRow({});
  $("#src-cancel").onclick = () => $("#modal-sources").classList.add("hidden");
  $("#src-save").onclick = async () => {
    const list = [...rows.children].map(tr => {
      const o = { id: tr.dataset.id };
      tr.querySelectorAll("input").forEach(i => { o[i.dataset.k] = i.value.trim(); });
      return o;
    }).filter(s => s.name || s.url);
    try {
      App.sources = await api("/api/sources", { method: "PUT", body: list });
      fillSourceList();
      $("#modal-sources").classList.add("hidden");
    } catch (err) {
      $("#src-err").textContent = err.message;
    }
  };
  $("#src-err").textContent = "";
  $("#modal-sources").classList.remove("hidden");
}

document.addEventListener("DOMContentLoaded", boot);
// Audio darf erst nach einer Nutzeraktion starten
document.addEventListener("pointerdown", () => AudioOut.ensure(), { once: false, passive: true });
