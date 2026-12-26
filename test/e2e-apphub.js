#!/usr/bin/env node
// Betrieb als App auf dem Align Controller: Der Controller im echten Programm, davor die Anfragen, wie sie ein
// HTTPS-Proxy unter /apps/stream-analyzer/ weiterreicht (Präfix behalten, abgeschnitten, per Header; fremder Host).
// Aufruf: test/e2e-apphub.js [programm]
"use strict";
const assert = require("node:assert/strict");
const { spawn, spawnSync } = require("node:child_process");
const fs = require("node:fs");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");

const BIN = path.resolve(process.argv[2] || "target/debug/stream-analyzer");
const BASE = "/apps/stream-analyzer";
const PORT = 18443;
const ORIGIN = "https://align.example";
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "sa-apphub-"));
const align = path.join(tmp, "align-host");
fs.mkdirSync(align);
const env = {
  ...process.env, APP_ID: "10042", APP_NAME: "stream-analyzer", ALIGN_HOST_DIR: align,
  DATA_DIR: path.join(tmp, "data"), LISTEN: `127.0.0.1:${PORT}`,
};
delete env.TLS_MODE;

function req(method, url, headers = {}, body) {
  return new Promise((resolve, reject) => {
    const r = http.request({ host: "127.0.0.1", port: PORT, method, path: url, headers: { host: "10.42.0.7:8443", ...headers } }, res => {
      let text = "";
      res.on("data", d => { text += d; });
      res.on("end", () => resolve({ status: res.statusCode, headers: res.headers, text }));
    });
    r.on("error", reject);
    r.end(body && JSON.stringify(body));
  });
}
const get = (url, headers) => req("GET", url, headers);
const fromPage = { origin: ORIGIN, "sec-fetch-site": "same-origin", "content-type": "application/json" };
const login = (url, headers) => req("POST", url, headers, { username: "admin", password: "password" });

async function main() {
  for (let i = 0; ; i++) {
    try { await get("/health"); break; } catch (e) { if (i > 50) throw e; await new Promise(r => setTimeout(r, 100)); }
  }

  // ohne TLS_MODE spricht die App HTTP; die Statusprüfung folgt demselben Standard
  assert.deepEqual(JSON.parse((await get("/health")).text), { status: "ok" });
  assert.equal(spawnSync(BIN, ["healthcheck"], { env }).status, 0, "healthcheck");

  for (const p of ["/", "/health", "/api/config", "/static/app.js"]) {
    assert.equal((await get(BASE + p)).status, 200, "mit Präfix: " + p);
    assert.equal((await get(p)).status, 200, "abgeschnitten: " + p);
    assert.equal((await get("/x/y" + p, { "x-forwarded-prefix": "/x/y" })).status, 200, "per Header: " + p);
  }
  assert.equal((await get(BASE + "-andere/api/config")).status, 404);
  const redirect = await get(BASE + "?a=1");
  assert.equal(redirect.status, 308);
  assert.equal(redirect.headers.location, BASE + "/?a=1");

  // alles, was die Seite lädt, muss relativ sein, sonst verlässt es den Präfix
  const html = (await get(BASE + "/")).text;
  const refs = [...html.matchAll(/(?:src|href)="([^"]+)"/g)].map(m => m[1]);
  assert.ok(refs.length > 5);
  for (const ref of refs) {
    assert.ok(!ref.startsWith("/"), "absolute Adresse: " + ref);
    assert.equal((await get(BASE + "/" + ref)).status, 200, ref);
  }

  // Schutz der Seite gilt auch mit Präfix
  assert.equal((await get(BASE + "/api/sources")).status, 401);
  const evil = { ...fromPage, origin: "https://evil.example" };
  assert.equal((await login(BASE + "/api/auth/login", { ...evil, "sec-fetch-site": "cross-site" })).status, 403);
  assert.equal((await login(BASE + "/api/auth/login", { ...evil, "sec-fetch-site": "same-site" })).status, 403);

  // Anmeldung hinter dem Proxy: Host passt nicht zum Origin; Cookie nur über HTTPS und nur für diese App
  const r = await login(BASE + "/api/auth/login", fromPage);
  assert.equal(r.status, 200, r.text);
  assert.match(r.headers["set-cookie"][0], /; Path=\/apps\/stream-analyzer; HttpOnly; SameSite=Strict; Secure$/);
  const cookie = r.headers["set-cookie"][0].split(";")[0];
  const pw = await req("POST", BASE + "/api/auth/password", { ...fromPage, cookie }, { old: "password", new: "ein-neues-Passwort" });
  assert.equal(pw.status, 200, pw.text);
  assert.equal((await get(BASE + "/api/sources", { cookie })).status, 200);
  const out = await req("POST", BASE + "/api/auth/logout", { ...fromPage, cookie }, {});
  assert.match(out.headers["set-cookie"][0], /^sa_session=; Path=\/apps\/stream-analyzer; Max-Age=0/);

  const info = JSON.parse(fs.readFileSync(path.join(align, "align-app.json"), "utf8"));
  assert.equal(info.APP_NAME, "stream-analyzer");
  assert.equal(info.APP_ID, "10042");
  assert.equal(info.WEB_PATH, BASE + "/");
  assert.match(info.CREATED_AT, /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/);
  console.log("OK: Betrieb als App unter " + BASE + "/");
}

const server = spawn(BIN, ["serve"], { env, stdio: ["ignore", "ignore", "pipe"] });
let log = "";
server.stderr.on("data", d => { log += d; });
main().catch(e => { console.error(e, "\n" + log); process.exitCode = 1; }).finally(() => {
  server.kill();
  fs.rmSync(tmp, { recursive: true, force: true });
});
