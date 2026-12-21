// StreamAnalyzer Helfer – Hintergrund der Erweiterung (Chrome/Edge: Service Worker, Firefox: Event-Seite).
//
// Die Erweiterung empfängt keine Medien. Sie startet und beendet den Helfer über Native Messaging
// und pflegt die Liste der zugelassenen Controller. Seiten zugelassener Controller bekommen ein
// kleines Brückenskript (content.js), über das sie den Status abfragen und den Helfer starten können.

const HOST = "de.traxpoint.streamanalyzer";
const BRIDGE_ID = "sa-bridge";
// Befehle, die eine Controller-Seite auslösen darf; alles andere nur aus dem Popup
const PAGE_CMDS = new Set(["status", "start"]);

function native(msg) {
  return chrome.runtime.sendNativeMessage(HOST, msg).then(
    r => r || { ok: false, error: "keine Antwort" },
    e => {
      const error = String(e && e.message || e);
      // Chrome: "Specified native messaging host not found.", Firefox: "No such native application …"
      const missing = /not found|no such native/i.test(error);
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
    return (u.protocol === "https:" || u.protocol === "http:") && u.origin.toLowerCase() === normOrigin(o)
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

async function registerBridge() {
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
  await setControllers((await controllers()).filter(o => o !== origin));
  return r;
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
      return native({ cmd: msg.cmd });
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
