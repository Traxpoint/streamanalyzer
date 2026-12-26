#!/usr/bin/env node
// Prüft die Erweiterung in echtem Firefox: Popup, Native Messaging, Zugriffsfreigabe und was eine Controller-Seite
// erfahren darf (Mozillas Richtlinien, docs/ANLEITUNG.md 4.4). Dazu Start und Installation des Helfers über die
// Controller-Seite, mit und ohne Erweiterung. Ohne npm-Pakete, spricht direkt mit geckodriver.
//
// Aufruf: test/e2e-firefox.js <stream-analyzer> [extension.zip]
// Umgebung: GECKODRIVER, FIREFOX (Pfade, Standard: aus PATH), FIREFOX_LIBS (LD_LIBRARY_PATH für Firefox)
"use strict";
const { spawn, spawnSync } = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");

const root = path.join(__dirname, "..");
const bin = path.resolve(process.argv[2] || path.join(root, "target/debug/stream-analyzer"));
const version = JSON.parse(fs.readFileSync(path.join(root, "extension/manifest.json"))).version;
const UUID = "11111111-2222-3333-4444-555555555555";
const POPUP = `moz-extension://${UUID}/popup.html`;
const [A, B, OTHER] = ["https://127.0.0.1:18501", "https://127.0.0.1:18502", "https://anderer.example:8443"];
const sleep = ms => new Promise(r => setTimeout(r, ms));

const home = fs.mkdtempSync(path.join(os.tmpdir(), "sa-firefox-"));
fs.mkdirSync(path.join(home, ".mozilla"));
const env = { ...process.env, HOME: home };
delete env.XDG_CONFIG_HOME;
const procs = [];
let session = null, failed = 0;

function check(name, ok, info = "") {
  if (!ok) failed++;
  console.log(ok ? "OK    " : "FEHLER", name, ok ? "" : JSON.stringify(info));
}
async function wd(method, url, body) {
  const r = await fetch("http://127.0.0.1:14444/session" + (session ? "/" + session : "") + url, {
    method, headers: { "content-type": "application/json" }, body: body && JSON.stringify(body),
  });
  const { value } = await r.json();
  if (!r.ok) throw new Error(`${url}: ${value.error}: ${value.message}`);
  return value;
}
const go = url => wd("POST", "/url", { url });
// Neuere Firefox-Versionen lassen WebDriver nicht mehr direkt auf moz-extension-Seiten: über die Browser-Oberfläche laden
async function goPopup() {
  await wd("POST", "/moz/context", { context: "chrome" });
  await js(`gBrowser.selectedBrowser.fixupAndLoadURIString(${JSON.stringify(POPUP)},
    { triggeringPrincipal: Services.scriptSecurityManager.getSystemPrincipal() });`);
  await wd("POST", "/moz/context", { context: "content" });
  const loaded = `return location.href === ${JSON.stringify(POPUP)} && document.readyState === "complete"`;
  for (let i = 0; i < 60; i++) {
    if (await js(loaded).catch(() => false)) return;
    await sleep(150);
  }
  throw new Error("Popup lädt nicht");
}
const js = script => wd("POST", "/execute/sync", { script, args: [] });
const jsAsync = (script, ...args) => wd("POST", "/execute/async", { script, args });
const find = async css => Object.values(await wd("POST", "/element", { using: "css selector", value: css }))[0];
const click = async css => wd("POST", `/element/${await find(css)}/click`, {});
async function until(script, want, ms = 10000) {
  let v;
  for (const end = Date.now() + ms; Date.now() < end; await sleep(150)) if ((v = await js(script)) === want) return v;
  return v;
}
const STATE = 'return document.querySelector("#state").className + ":" + document.querySelector("#stop").disabled';
const LIST = 'return document.querySelectorAll("#list li button").length / 2';
const KIND = 'return document.querySelector("#banner").dataset.kind || ""';
const PACKAGE_LINKS = 'return [...document.querySelectorAll("#banner .install a.tb")].map(a => a.textContent).join()';
// "ok" = verbunden, sonst die Art des Hinweisbands
const PILL = 'return document.querySelector("#helper-state").classList.contains("ok") ? "ok" : document.querySelector("#banner").dataset.kind || ""';
const BRIDGE = "return document.documentElement.dataset.saExtension || null";

async function allow(origin) {
  const id = await find("#origin");
  await wd("POST", `/element/${id}/clear`, {});
  await wd("POST", `/element/${id}/value`, { text: origin });
  await click("#add button");
  await sleep(800);
  return js('return document.querySelector("#err").textContent');
}
function nativeHost(msg) {
  const m = Buffer.from(JSON.stringify(msg)), len = Buffer.alloc(4);
  len.writeUInt32LE(m.length);
  return spawnSync(bin, ["native-host"], { env, input: Buffer.concat([len, m]), timeout: 12000 });
}
// Menüdatei aus dem Paket für diesen Benutzer eintragen, mit dem Programm aus dem Test
function registerScheme() {
  const name = "de.traxpoint.streamanalyzer.url-handler.desktop";
  const dir = path.join(home, ".local/share/applications");
  fs.mkdirSync(dir, { recursive: true });
  const text = fs.readFileSync(path.join(root, "packaging/linux", name), "utf8");
  fs.writeFileSync(path.join(dir, name), text.replace("Exec=stream-analyzer ", `Exec=${bin} `));
  const scheme = /^MimeType=(.*);$/m.exec(text)[1];
  fs.writeFileSync(path.join(dir, "mimeinfo.cache"), `[MIME Cache]\n${scheme}=${name};\n`);
}
// Firefox fragt vor dem Öffnen von streamanalyzer: nach. „Immer erlauben“ ankreuzen und bestätigen.
async function allowScheme() {
  await wd("POST", "/moz/context", { context: "chrome" });
  const done = await until(`const d = gBrowser.getTabDialogBox(gBrowser.selectedBrowser).getTabDialogManager()._dialogs[0];
    const doc = d && d._frame.contentDocument, dlg = doc && doc.querySelector("dialog");
    if (!dlg || !dlg.getButton("accept") || dlg.getButton("accept").disabled) return false;
    const box = doc.querySelector("#remember");
    if (!box) return doc.location.href;
    if (!box.checked) box.click();
    dlg.getButton("accept").click();
    return true;`, true);
  await wd("POST", "/moz/context", { context: "content" });
  return done;
}
const page = cmd => jsAsync(`const [cmd, done] = arguments;
  addEventListener("message", e => { if (e.data && e.data.sa === "ext-res" && e.data.id === "t-" + cmd) done(e.data.result); });
  postMessage({ sa: "ext-req", id: "t-" + cmd, cmd }, location.origin);
  setTimeout(() => done("keine Antwort"), 12000);`, cmd);

(async () => {
  const setup = spawnSync(bin, ["native-install"], { env, encoding: "utf8" });
  if (setup.status !== 0) throw new Error(setup.stderr);
  for (const o of [A, B]) {
    const port = new URL(o).port;
    procs.push(spawn(bin, ["serve", "--listen", "127.0.0.1:" + port, "--data-dir", path.join(home, port)], { env, stdio: "ignore" }));
  }
  let zip = process.argv[3];
  if (!zip) {
    const r = spawnSync(path.join(root, "packaging/extension/build.sh"), [path.join(home, "zip")], { encoding: "utf8" });
    if (r.status !== 0) throw new Error(r.stderr);
    zip = r.stdout.trim();
  }
  const genv = { ...env };
  if (process.env.FIREFOX_LIBS) genv.LD_LIBRARY_PATH = process.env.FIREFOX_LIBS;
  procs.push(spawn(process.env.GECKODRIVER || "geckodriver", ["--port", "14444", "--allow-system-access"], { env: genv, stdio: "ignore" }));
  for (let i = 0; i < 40; i++) {
    try { await fetch("http://127.0.0.1:14444/status"); break; } catch (_) { await sleep(250); }
  }
  const s = await wd("POST", "", { capabilities: { alwaysMatch: {
    acceptInsecureCerts: true,
    "moz:firefoxOptions": {
      args: ["-headless"],
      ...(process.env.FIREFOX ? { binary: process.env.FIREFOX } : {}),
      prefs: {
        "extensions.webextensions.uuids": JSON.stringify({ "streamanalyzer@traxpoint.de": UUID }),
        "extensions.webextOptionalPermissionPrompts": false, // Nachfrage gilt als erlaubt
        "network.proxy.type": 0,
      },
    },
  } } });
  session = s.sessionId;
  console.log("Firefox", s.capabilities.browserVersion);
  await wd("POST", "/moz/addon/install", { path: path.resolve(zip), temporary: true });

  await goPopup();
  check("Popup: Helfer eingerichtet, gestoppt", await until(STATE, "bad:true") === "bad:true"
    && await js('return document.querySelector("#install").classList.contains("hidden")'));
  check("unverschlüsselter Controller abgelehnt", (await allow("http://192.0.2.5:8443")).includes("https"));
  let err = await allow(OTHER);
  check("weiterer Controller zugelassen", err === "", err);
  err = await allow(A);
  check("Controller zugelassen, Zugriff erteilt", err === "" && await until(LIST, 2) === 2, err);

  await go(A + "/");
  let v = await until(BRIDGE, version);
  check("Seite erkennt die Erweiterung", v === version, v);
  v = await page("start");
  check("Start: Seite erfährt nur den Zustand", JSON.stringify(v) === '{"ok":true,"running":true}', v);
  v = await page("status");
  check("Status: Seite erfährt nur den Zustand", JSON.stringify(v) === '{"ok":true,"running":true}', v);
  for (const cmd of ["stop", "controllers", "origins"]) {
    v = await page(cmd);
    check(`„${cmd}“ ist für Seiten gesperrt`, v.error === "not_allowed", v);
  }
  await go(B + "/");
  await sleep(1000);
  v = await js(BRIDGE);
  check("anderer Port desselben Rechners sieht nichts", v === null, v);

  await goPopup();
  check("Popup: Helfer läuft", await until(STATE, "ok:false") === "ok:false");
  await click("#stop");
  check("Popup beendet den Helfer", await until(STATE, "bad:true") === "bad:true");
  for (const left of [1, 0]) {
    await click("#list li button:last-child");
    await until(LIST, left);
  }
  await sleep(500);
  v = await jsAsync("const done = arguments[0]; chrome.permissions.getAll().then(p => done(p.origins));");
  check("Entfernen gibt den Zugriff zurück", v.length === 0, v);
  const cfg = fs.readdirSync(home, { recursive: true }).find(f => path.basename(f) === "helper.json");
  v = JSON.parse(fs.readFileSync(path.join(home, cfg))).allowed_origins;
  check("Entfernen löscht die Adressen im Helfer", v.length === 0, v);
  await go(A + "/");
  await sleep(1000);
  check("danach keine Brücke mehr", await js(BRIDGE) === null);

  // ---------- Controller-Seite ohne Erweiterung ----------
  const downloads = path.join(home, new URL(A).port, "downloads");
  const deb = "stream-analyzer_9.9.9+ubuntu24.04_amd64.deb";
  fs.mkdirSync(downloads, { recursive: true });
  for (const f of [deb, "stream-analyzer_9.9.9+deb13_amd64.deb", "erweiterung.zip"]) fs.writeFileSync(path.join(downloads, f), "x");
  v = await jsAsync(`const done = arguments[0];
    const post = (u, b) => fetch(u, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(b) });
    post("/api/auth/login", { username: "admin", password: "password" })
      .then(() => post("/api/auth/password", { old: "password", new: "Test-Passwort-1" })).then(r => done(r.status));`);
  check("Anmeldung am Controller", v === 200, v);
  await go(A + "/");
  v = await until(PACKAGE_LINKS, "Ubuntu 24.04,Debian 13");
  check("Helfer fehlt: Installation wird angeboten", ["Ubuntu 24.04,Debian 13", "Debian 13,Ubuntu 24.04"].includes(v), v);
  // Klick ohne Navigation auslösen, damit Firefox nichts herunterlädt
  await js(`const a = [...document.querySelectorAll("#banner a.tb")].find(a => a.textContent.startsWith("Ubuntu"));
    a.addEventListener("click", e => e.preventDefault()); a.click();`);
  v = await js('return document.querySelector("#banner code").textContent');
  check("Befehl passt zum gewählten Paket", v === `sudo apt install "$(xdg-user-dir DOWNLOAD)/${deb}"`, v);
  await click("#banner button.primary"); // noch nicht installiert: kein Programm für die Adresse
  v = await until('return !!document.querySelector("#banner span.err") && document.querySelector("#banner span.err").textContent !== ""', true, 20000);
  check("Start ohne installierten Helfer: Seite bleibt und meldet es", v === true, v);
  v = await js('return document.querySelector("#banner code") && document.querySelector("#banner code").textContent');
  check("Anleitung bleibt bei der nächsten Prüfung stehen", (v || "").includes(deb), v);

  registerScheme();
  await click("#banner button.primary");
  v = await allowScheme();
  check("Firefox fragt nach, „immer erlauben“", v === true, v);
  v = await until(PILL, "allow", 20000);
  check("Knopf startet den Helfer ohne Erweiterung", v === "allow", v);
  nativeHost({ cmd: "allow", origin: A });
  check("zugelassen: Seite ist verbunden", await until(PILL, "ok", 15000) === "ok");
  nativeHost({ cmd: "stop" });
  await go(A + "/");
  v = await until(PILL, "ok", 15000);
  check("beim nächsten Laden startet der Helfer von selbst", v === "ok", v);
  nativeHost({ cmd: "stop" });

  // ---------- Erweiterung da, Helfer noch nicht installiert ----------
  await goPopup();
  err = await allow(A);
  check("Controller erneut zugelassen", err === "", err);
  const off = spawnSync(bin, ["native-install", "--uninstall"], { env, encoding: "utf8" });
  if (off.status !== 0) throw new Error(off.stderr);
  await goPopup();
  v = await until('return document.querySelector("#install").classList.contains("hidden")', false);
  check("Popup bietet die Installation an", v === false && await js('return !document.querySelector("#get").disabled'));
  await go(A + "/");
  v = await until(KIND, "ext-install");
  check("Seite bietet die Installation an, obwohl die Erweiterung da ist", v === "ext-install" && await js(PACKAGE_LINKS) !== "", v);
  if (spawnSync(bin, ["native-install"], { env }).status !== 0) throw new Error("native-install");
  v = await until(PILL, "ok", 25000);
  check("nach der Installation startet der Helfer von selbst", v === "ok", v);
  nativeHost({ cmd: "stop" });
})().catch(e => { failed++; console.error("FEHLER", e.message); }).finally(async () => {
  // Läuft der Helfer nach einem Fehler noch, über den Native-Host beenden
  if (failed) nativeHost({ cmd: "stop" });
  if (session) await wd("DELETE", "").catch(() => {});
  for (const p of procs) p.kill();
  await sleep(500);
  fs.rmSync(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
  console.log(failed ? `${failed} Fehler` : "alles in Ordnung");
  process.exit(failed ? 1 : 0);
});
