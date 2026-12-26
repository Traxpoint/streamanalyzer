// Ende-zu-Ende: echte Ströme (ffmpeg bzw. VLC als Sender) werden mit der .xspf-Datei der Oberfläche in
// VLC geöffnet. Bestanden ist ein Weg nur, wenn VLC Bilder dekodiert (Einzelbilder als PNG).
// Aufruf: node test/e2e-vlc.js [Pfad zu vlc] – läuft unter Linux, macOS und Windows, alle Wege gleichzeitig.
"use strict";
const { spawn, spawnSync } = require("node:child_process");
const fs = require("node:fs");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");
const Vlc = require("../static/vlc.js");

const vlc = process.argv[2] || "vlc";
const work = fs.mkdtempSync(path.join(os.tmpdir(), "sa-vlc-"));
const sleep = ms => new Promise(r => setTimeout(r, ms));
const procs = new Set();
// VLC startet nicht als root (Container)
const drop = process.getuid && process.getuid() === 0 ? { uid: 65534, gid: 65534 } : {};
if (drop.uid) fs.chownSync(work, drop.uid, drop.gid);

function run(cmd, args, opts = {}) {
  const p = spawn(cmd, args, { stdio: ["ignore", "pipe", "pipe"], ...opts });
  p.log = "";
  p.stdout.on("data", d => { p.log += d; });
  p.stderr.on("data", d => { p.log += d; });
  p.on("error", e => { p.log += e; });
  procs.add(p);
  return p;
}
const env = { ...process.env, HOME: process.platform === "linux" ? work : process.env.HOME, XDG_RUNTIME_DIR: work };
const runVlc = args => run(vlc, ["-I", "dummy", "--ignore-config",
  ...(process.platform === "darwin" ? [] : ["--no-one-instance"]), "-vv", ...args], { env, ...drop });

const protocols = (spawnSync("ffmpeg", ["-hide_banner", "-protocols"], { encoding: "utf8" }).stdout || "").split(/\s+/);
const ts = path.join(work, "in.ts");
const made = spawnSync("ffmpeg", ["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=25",
  "-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=48000", "-t", "40", "-c:v", "libx264", "-preset", "ultrafast",
  "-pix_fmt", "yuv420p", "-g", "25", "-c:a", "aac", "-f", "mpegts", ts], { encoding: "utf8", timeout: 60000 });
if (made.status !== 0) throw new Error("ffmpeg: " + (made.stderr || made.error));
fs.chmodSync(ts, 0o644);

const send = (...out) => run("ffmpeg", ["-loglevel", "error", "-re", "-stream_loop", "-1", "-i", ts, "-map", "0", "-c", "copy", ...out]);
// SRT-Server nehmen nach einem Abbruch neue Empfänger an; ffmpeg beendet sich. Darum neu starten: VLC verbindet
// sich nach einem gescheiterten Verbindungsaufbau selbst neu, und genau das muss am Ende zum Bild führen.
function serveSrt(url) {
  const s = { restarts: 0, stopped: false, log: "", stop() { this.stopped = true; } };
  const next = () => {
    s.p = send("-f", "mpegts", url);
    s.p.on("exit", () => {
      s.log += s.p.log;
      procs.delete(s.p);
      if (!s.stopped) { s.restarts++; setTimeout(() => s.stopped || next(), 200); }
    });
  };
  next();
  return s;
}
const srt = !protocols.includes("srt") && "ffmpeg ohne SRT";
// Debian und Ubuntu liefern VLC ohne live555, also ohne RTSP. Die Pakete von videolan.org haben es.
const modules = spawnSync(vlc, ["-I", "dummy", "--ignore-config", "--list"], { encoding: "utf8", env, ...drop, maxBuffer: 1e8, timeout: 60000, killSignal: "SIGKILL" });
if (modules.error) throw new Error("vlc --list: " + modules.error + "\n" + (modules.stderr || "").slice(-2000));
const rtsp = !/live555/.test((modules.stdout || "") + (modules.stderr || "")) && "dieses VLC hat kein RTSP (live555)";

const cases = [
  { name: "udp-multicast", url: "udp://239.255.77.1:15000?fifo_size=1000000", send: () => send("-f", "mpegts", "udp://239.255.77.1:15000?pkt_size=1316&ttl=1") },
  { name: "udp-unicast", url: "udp://127.0.0.1:15001", send: () => send("-f", "mpegts", "udp://127.0.0.1:15001?pkt_size=1316") },
  { name: "rtp", url: "rtp://@239.255.77.2:15004", send: () => send("-f", "rtp_mpegts", "rtp://239.255.77.2:15004?ttl=1") },
  { name: "srt", url: "srt://127.0.0.1:15010?latency=200000", skip: srt, send: () => serveSrt("srt://127.0.0.1:15010?mode=listener") },
  { name: "srt-passwort", url: "srt://127.0.0.1:15011?passphrase=geheim12345&pbkeylen=16&streamid=buehne", skip: srt,
    send: () => serveSrt("srt://127.0.0.1:15011?mode=listener&passphrase=geheim12345&pbkeylen=16") },
  { name: "rtsp", url: "rtsp://127.0.0.1:15054/live", skip: rtsp, send: () => runVlc([ts, "--loop", "--sout", "#rtp{sdp=rtsp://127.0.0.1:15054/live}", "--sout-keep"]) },
  { name: "rtsp-tcp", url: "rtsp://127.0.0.1:15055/live?tcp", skip: rtsp, send: () => runVlc([ts, "--loop", "--sout", "#rtp{sdp=rtsp://127.0.0.1:15055/live}", "--sout-keep"]) },
  { name: "hls", url: "http://127.0.0.1:15080/live.m3u8?a=1&b=2", send: () => {
    const dir = path.join(work, "hls-server");
    fs.mkdirSync(dir);
    http.createServer((q, r) => fs.readFile(path.join(dir, path.basename(q.url.split("?")[0])), (e, d) => {
      r.writeHead(e ? 404 : 200, { "content-type": q.url.includes(".m3u8") ? "application/vnd.apple.mpegurl" : "video/mp2t" });
      r.end(d);
    })).listen(15080, "127.0.0.1").unref();
    return send("-f", "hls", "-hls_time", "1", "-hls_list_size", "8", "-hls_flags", "delete_segments", path.join(dir, "live.m3u8"));
  } },
];

async function check(c) {
  if (c.skip) return { c };
  const sender = c.send();
  await sleep(6000);
  const shots = path.join(work, c.name);
  fs.mkdirSync(shots);
  if (drop.uid) fs.chownSync(shots, drop.uid, drop.gid);
  const file = path.join(work, Vlc.fileName(c.name));
  fs.writeFileSync(file, Vlc.xspf(c.url, c.name));
  const player = runVlc(["--no-audio", "--vout", "dummy", "--video-filter", "scene", "--scene-format", "png",
    "--scene-ratio", "10", "--scene-prefix", "f", "--scene-path", shots, file]);
  let n = 0;
  for (let i = 0; i < 50 && n < 5; i++) {
    await sleep(500);
    n = fs.readdirSync(shots).filter(f => fs.statSync(path.join(shots, f)).size > 1000).length;
  }
  player.kill();
  if (sender.stop) sender.stop(); // übrige Sender beendet das Aufräumen am Schluss
  return { c, n, restarts: sender.restarts, log: player.log, senderLog: sender.log };
}

(async () => {
  let bad = 0;
  for (const r of await Promise.all(cases.map(check))) {
    const v = Vlc.convert(r.c.url).url;
    if (r.c.skip) { console.log(`ÜBERSPRUNGEN ${r.c.name}: ${r.c.skip}`); continue; }
    const ok = r.n >= 5;
    console.log(`${ok ? "OK    " : "FEHLER"} ${r.c.name.padEnd(14)} ${v}  (${r.n} Bilder${r.restarts ? `, Sender ${r.restarts}× neu gestartet` : ""})`);
    if (!ok) {
      bad++;
      console.log(r.log.split("\n").filter(l => /error|access|failed|cannot|srt|rtsp/i.test(l)).slice(-25).join("\n"));
      console.log("Sender:", r.senderLog.slice(-600));
    }
  }
  // Windows gibt Dateien erst frei, wenn die Prozesse wirklich beendet sind
  await Promise.all([...procs].map(p => p.exitCode !== null || p.signalCode || !p.pid ? 0 : new Promise(done => {
    p.on("exit", done);
    // Chocolatey startet ffmpeg über ein Hilfsprogramm: unter Windows den ganzen Prozessbaum beenden
    if (process.platform === "win32") spawnSync("taskkill", ["/pid", String(p.pid), "/T", "/F"]);
    else p.kill("SIGKILL");
    setTimeout(done, 5000);
  })));
  if (process.env.SA_KEEP) console.log(work); else fs.rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
  process.exit(bad ? 1 : 0);
})();
