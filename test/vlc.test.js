// Adressumsetzung für VLC. Aufruf: node --test test/vlc.test.js
"use strict";
const test = require("node:test");
const assert = require("node:assert");
const Vlc = require("../static/vlc.js");
const url = s => Vlc.convert(s).url;

test("UDP und RTP", () => {
  assert.equal(url("udp://@239.1.1.1:5000"), "udp://@239.1.1.1:5000");
  assert.equal(url("udp://239.1.1.1:5000?fifo_size=1000000&localaddr=10.0.0.2"), "udp://@239.1.1.1:5000");
  assert.equal(url("udp://239.1.1.1:5000?sources=10.0.0.9"), "udp://10.0.0.9@239.1.1.1:5000");
  assert.equal(url("rtp://10.0.0.9@232.1.1.1:5004"), "rtp://10.0.0.9@232.1.1.1:5004");
  assert.equal(url("udp://127.0.0.1:5000"), "udp://@:5000");
  assert.equal(url("udp://:5000"), "udp://@:5000");
  assert.equal(url("rtp://[ff15::1]:5004"), "rtp://@[ff15::1]:5004");
});

test("SRT: Mikrosekunden werden Millisekunden", () => {
  assert.equal(url("srt://10.0.0.5:9000"), "srt://10.0.0.5:9000");
  assert.equal(url("srt://:9000?mode=listener&latency=200000&pkt_size=1316"), "srt://:9000?mode=listener&latency=200");
  assert.equal(url("srt://h:9?passphrase=geheim12345&pbkeylen=16&streamid=a/b"), "srt://h:9?passphrase=geheim12345&key-length=16&streamid=a/b");
});

test("RTSP und HTTP", () => {
  assert.equal(url("rtsp://user:pw@cam/stream?ch=1&sub=0"), "rtsp://user:pw@cam/stream?ch=1&sub=0");
  assert.deepEqual(Vlc.convert("rtsp://cam/stream?tcp"), { url: "rtsp://cam/stream", options: ["rtsp-tcp"] });
  assert.equal(url("https://server/live.m3u8?token=a&b=c"), "https://server/live.m3u8?token=a&b=c");
});

test("nicht unterstützt", () => {
  for (const s of ["rtsps://cam/x", "rist://@:5000", "unsinn", "vlc://quit"]) assert.throws(() => Vlc.convert(s), { code: "vlc_unsupported" });
});

test("Hinweise auf Einschränkungen", () => {
  assert.equal(Vlc.note("rtsp://cam/x", "X11; Linux x86_64"), "vlc.rtsp");
  assert.equal(Vlc.note("rtsp://cam/x", "Windows NT 10.0"), "");
  assert.equal(Vlc.note("srt://:9000?latency=200&mode=listener", "Windows NT 10.0"), "vlc.srtlistener");
});

test("Playlist und Dateiname sind sicher", () => {
  const x = Vlc.xspf("https://s/a.m3u8?a=1&b=2", "<Kamera> & \"1\"");
  assert.ok(x.includes("<location>https://s/a.m3u8?a=1&#38;b=2</location>"));
  assert.ok(x.includes("<title>&#60;Kamera&#62; &#38; &#34;1&#34;</title>"));
  assert.equal(Vlc.fileName("../Bühne 1/2"), "vlc-Buhne-1-2.xspf");
  assert.equal(Vlc.fileName(""), "vlc-stream.xspf");
});

test("Systeme mit Helfer-Paket", () => {
  assert.ok(Vlc.helperPlatform("Mozilla/5.0 (X11; Ubuntu; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0"));
  for (const ua of ["Mozilla/5.0 (Windows NT 10.0; Win64; x64)", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", "Mozilla/5.0 (Linux; Android 15)", "Mozilla/5.0 (X11; CrOS x86_64)"]) assert.ok(!Vlc.helperPlatform(ua));
});
