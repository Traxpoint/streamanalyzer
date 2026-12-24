// StreamAnalyzer Helfer – Hintergrund der Erweiterung (Firefox: Event-Seite).
//
// Die Erweiterung empfängt keine Medien. Sie startet und beendet den Helfer über Native Messaging
// und pflegt die Liste der zugelassenen Controller. Seiten zugelassener Controller bekommen ein
// kleines Brückenskript (content.js), über das sie den Status abfragen und den Helfer starten können.
//
// Mozillas Richtlinien (docs/ANLEITUNG.md 4.4): An Webseiten geht nur, ob der Helfer läuft – keine Adressen anderer
// Controller, Versionen oder Fehlertexte. An den Helfer geht nur die Adresse, die der Nutzer zulässt.

const HOST = "de.traxpoint.streamanalyzer";
const BRIDGE_ID = "sa-bridge";
// Befehle, die eine Controller-Seite auslösen darf; alles andere nur aus dem Popup
const PAGE_CMDS = new Set(["status", "start"]);

function native(msg) {
  return chrome.runtime.sendNativeMessage(HOST, msg).then(
    r => r || { ok: false, error: "keine Antwort" },
    e => {
      const error = String(e && e.message || e);
      // Firefox: "No such native application …"
      const missing = /no such native/i.test(error);
      return { ok: false, installed: missing ? false : undefined, error };
    },
  );
}

function normOrigin(o) {
  return String(o || "").trim().replace(/\/+$/, "").toLowerCase();
}

function validOrigin(o) {
  try {
    const u = new URL(o);
    // Unverschlüsselt nur auf diesem PC
    const local = u.hostname === "localhost" || u.hostname === "127.0.0.1";
    return (u.protocol === "https:" || (u.protocol === "http:" && local)) && u.origin.toLowerCase() === normOrigin(o)
      && !u.username && !u.password;
  } catch (_) { return false; }
}

// Muster für Berechtigungen und Brückenskript: Ports gehören nicht ins Muster (Firefox),
// der genaue Origin wird bei jeder Nachricht geprüft.
function pattern(origin) {
  const u = new URL(origin);
  return u.protocol + "//" + u.hostname + "/*";
}

async function controllers() {
  const { controllers = [] } = await chrome.storage.local.get("controllers");
  return controllers;
}

async function setControllers(list) {
  await chrome.storage.local.set({ controllers: [...new Set(list.map(normOrigin))] });
  await registerBridge();
}

// Zulassen und Zugriffsfreigabe lösen das fast gleichzeitig aus: nacheinander ausführen
let bridgeQueue = Promise.resolve();
function registerBridge() {
  bridgeQueue = bridgeQueue.then(updateBridge).catch(e => console.error("Brückenskript:", e));
  return bridgeQueue;
}

async function updateBridge() {
  try {
    await chrome.scripting.unregisterContentScripts({ ids: [BRIDGE_ID] });
  } catch (_) { /* war nicht registriert */ }
  const granted = [];
  for (const o of await controllers()) {
    const p = pattern(o);
    if (await chrome.permissions.contains({ origins: [p] })) granted.push(p);
  }
  if (!granted.length) return;
  await chrome.scripting.registerContentScripts([{
    id: BRIDGE_ID,
    matches: [...new Set(granted)],
    js: ["content.js"],
    runAt: "document_start",
    allFrames: false,
  }]);
}

async function allow(origin) {
  origin = normOrigin(origin);
  if (!validOrigin(origin)) return { ok: false, error: "bad_origin" };
  const r = await native({ cmd: "allow", origin });
  if (!r.ok) return r;
  await setControllers([...(await controllers()), origin]);
  return r;
}

async function remove(origin) {
  origin = normOrigin(origin);
  const r = await native({ cmd: "remove", origin });
  const rest = (await controllers()).filter(o => o !== origin);
  await setControllers(rest);
  // Zugriff auf die Seite zurückgeben, wenn kein anderer Port desselben Rechners mehr zugelassen ist
  if (validOrigin(origin) && !rest.some(o => pattern(o) === pattern(origin))) {
    await chrome.permissions.remove({ origins: [pattern(origin)] }).catch(() => false);
  }
  return r;
}

// Antwort für eine Webseite: nur das Nötigste, nie die Antwort des Helfers selbst
function forPage(r) {
  if (r.ok) return { ok: true, running: r.running === true };
  return { ok: false, error: r.installed === false ? "not_installed" : "helper_error" };
}

chrome.runtime.onMessage.addListener((msg, sender, reply) => {
  (async () => {
    const fromPage = !!(sender.tab && sender.url && !sender.url.startsWith(chrome.runtime.getURL("")));
    if (fromPage) {
      // Nur genau zugelassene Controller-Origins (inkl. Port) und nur Status/Start
      const origin = normOrigin(sender.origin || new URL(sender.url).origin);
      if (!(await controllers()).includes(origin) || !PAGE_CMDS.has(msg && msg.cmd)) {
        return { ok: false, error: "not_allowed" };
      }
      return forPage(await native({ cmd: msg.cmd }));
    }
    switch (msg && msg.cmd) {
      case "status": return native({ cmd: "status" });
      case "start": return native({ cmd: "start" });
      case "stop": return native({ cmd: "stop" });
      case "allow": return allow(msg.origin);
      case "remove": return remove(msg.origin);
      case "controllers": return { ok: true, controllers: await controllers() };
      default: return { ok: false, error: "unknown" };
    }
  })().then(reply, e => reply({ ok: false, error: String(e) }));
  return true; // Antwort kommt asynchron
});

chrome.permissions.onAdded.addListener(() => registerBridge());
chrome.permissions.onRemoved.addListener(() => registerBridge());
chrome.runtime.onInstalled.addListener(() => registerBridge());
chrome.runtime.onStartup.addListener(() => registerBridge());
