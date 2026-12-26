// Popup der Erweiterung: Status, Start/Stopp, zugelassene Controller.
const $ = s => document.querySelector(s);
const t = k => chrome.i18n.getMessage(k) || k;
const send = msg => chrome.runtime.sendMessage(msg);

document.querySelectorAll("[data-i18n]").forEach(e => { e.textContent = t(e.dataset.i18n); });
$("#origin").placeholder = t("addPlaceholder");

function showErr(e) { $("#err").textContent = e ? String(e) : ""; }

async function refresh() {
  const s = await send({ cmd: "status" });
  const state = $("#state");
  $("#install").classList.toggle("hidden", s.installed !== false);
  $("#add button").disabled = s.installed === false;
  if (s.installed === false) {
    state.textContent = t("notInstalled");
    state.className = "bad";
    $("#ver").textContent = "";
    $("#start").disabled = $("#stop").disabled = true;
  } else if (s.ok && s.running) {
    state.textContent = t("running");
    state.className = "ok";
    const h = s.helper || {};
    $("#ver").textContent = (h.version ? "v" + h.version : "") + (h.active_sessions ? " · " + t("sessions") + ": " + h.active_sessions : "");
    $("#start").disabled = true;
    $("#stop").disabled = false;
  } else {
    state.textContent = t("stopped");
    state.className = "bad";
    $("#ver").textContent = s.host_version ? "v" + s.host_version : "";
    $("#start").disabled = false;
    $("#stop").disabled = true;
  }
  if (s.installed !== false && !s.ok) showErr(s.error);
  const { controllers = [] } = await send({ cmd: "controllers" });
  const list = $("#list");
  list.replaceChildren();
  if (!controllers.length) {
    const li = document.createElement("li");
    li.className = "muted";
    li.textContent = t("noControllers");
    list.append(li);
  }
  for (const o of controllers) {
    const li = document.createElement("li");
    const span = document.createElement("span");
    span.textContent = o;
    span.title = o;
    const open = document.createElement("button");
    open.textContent = t("open");
    open.onclick = () => chrome.tabs.create({ url: o + "/" });
    const rm = document.createElement("button");
    rm.textContent = t("remove");
    rm.onclick = async () => { showErr(""); const r = await send({ cmd: "remove", origin: o }); if (!r.ok) showErr(r.error); refresh(); };
    li.append(span, open, rm);
    list.append(li);
  }
}

async function run(cmd) {
  showErr("");
  $("#start").disabled = $("#stop").disabled = true;
  const r = await send({ cmd });
  if (!r.ok) showErr(r.error);
  refresh();
}
$("#start").onclick = () => run("start");
$("#stop").onclick = () => run("stop");
// Paket und Schritte zeigt die Controller-Seite; ohne zugelassenen Controller die Release-Seite des Projekts
$("#get").onclick = async () => {
  const { controllers = [] } = await send({ cmd: "controllers" });
  await chrome.tabs.create({ url: controllers.length ? controllers[0] + "/" : "https://github.com/Traxpoint/streamanalyzer/releases" });
  window.close();
};

$("#add").onsubmit = async ev => {
  ev.preventDefault();
  showErr("");
  let u;
  try { u = new URL($("#origin").value.trim()); } catch (_) { showErr(t("badOrigin")); return; }
  const local = u.hostname === "localhost" || u.hostname === "127.0.0.1";
  if (u.protocol !== "https:" && !(u.protocol === "http:" && local)) { showErr(t("badOrigin")); return; }
  // Firefox erlaubt die Nachfrage nur unmittelbar im Klick, also vor jedem await. Der Dialog kann das Popup
  // schließen – deshalb die Adresse gleich danach übergeben, ohne auf die Antwort zu warten.
  const origins = [u.protocol + "//" + u.hostname + "/*"];
  const asked = chrome.permissions.request({ origins }).catch(() => false);
  const r = await send({ cmd: "allow", origin: u.origin });
  if (!r.ok) { showErr(r.error === "bad_origin" ? t("badOrigin") : r.error); return; }
  $("#origin").value = "";
  refresh();
  if (!await asked) showErr(t("permDenied"));
};

// Adresse des aktuellen Tabs vorschlagen
chrome.tabs.query({ active: true, currentWindow: true }).then(([tab]) => {
  try {
    const u = new URL(tab.url);
    if (u.protocol === "https:") $("#origin").value = u.origin;
  } catch (_) { /* kein Tab */ }
});

refresh();
