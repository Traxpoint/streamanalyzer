#!/usr/bin/env node
// Prüft die Erweiterung in echtem Firefox: Popup, Native Messaging, Zugriffsfreigabe und was eine Controller-Seite
// erfahren darf (Mozillas Richtlinien, docs/ANLEITUNG.md 4.4). Ohne npm-Pakete, spricht direkt mit geckodriver.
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
const BRIDGE = "return document.documentElement.dataset.saExtension || null";

async function allow(origin) {
  const id = await find("#origin");
  await wd("POST", `/element/${id}/clear`, {});
  await wd("POST", `/element/${id}/value`, { text: origin });
  await click("#add button");
  await sleep(800);
  return js('return document.querySelector("#err").textContent');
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
})().catch(e => { failed++; console.error("FEHLER", e.message); }).finally(async () => {
  // Läuft der Helfer nach einem Fehler noch, über den Native-Host beenden
  if (failed) {
    const m = Buffer.from('{"cmd":"stop"}'), len = Buffer.alloc(4);
    len.writeUInt32LE(m.length);
    spawnSync(bin, ["native-host"], { env, input: Buffer.concat([len, m]), timeout: 8000 });
  }
  if (session) await wd("DELETE", "").catch(() => {});
  for (const p of procs) p.kill();
  await sleep(500);
  fs.rmSync(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
  console.log(failed ? `${failed} Fehler` : "alles in Ordnung");
  process.exit(failed ? 1 : 0);
});
