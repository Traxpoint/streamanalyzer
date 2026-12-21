// Ein Wiedergabefenster: WebSocket zum Helfer auf diesem PC, Dekodierung im Browser per
// WebCodecs (GPU bevorzugt). Kann der Browser einen Codec nicht, dekodiert der Helfer lokal
// und schickt JPEG bzw. PCM. Mediendaten laufen nie über den Controller.
"use strict";

const KIND_VIDEO = 1, KIND_AUDIO = 2, KIND_JPEG = 3, KIND_PCM = 4;
const HEADER = 12;

// Gemeinsamer Audio-Kontext (erst nach einer Nutzeraktion möglich)
const AudioOut = {
  ctx: null,
  ensure() {
    if (!this.ctx) {
      const AC = window.AudioContext || window.webkitAudioContext;
      if (!AC) return null;
      this.ctx = new AC({ latencyHint: "interactive" });
    }
    if (this.ctx.state === "suspended") this.ctx.resume().catch(() => {});
    return this.ctx;
  },
};

function b64ToBytes(s) {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

class Player {
  constructor(index, root, hooks) {
    this.index = index;
    this.root = root;
    this.hooks = hooks; // { helperWs(), onAlert(player, alert), onChange(player) }
    this.canvas = root.querySelector("canvas.video");
    this.g = this.canvas.getContext("2d", { alpha: false, desynchronized: true });
    this.meters = [...root.querySelectorAll(".meter i")];
    this.url = "";
    this.name = "";
    this.volume = 1;
    this.muted = index !== 0; // nur das erste Fenster hat anfangs Ton
    this.ws = null;
    this.want = false;
    this.state = "empty";
    this.info = {};
    this.stats = null;
    this.alerts = [];
    this.peaks = [0, 0];
    this.reset();
  }

  reset() {
    this.closeDecoders();
    this.vdec = null; this.adec = null;
    this.videoMode = null; this.audioMode = null;
    this.waitKey = true;
    this.audioConfigured = false;
    this.nextAudio = 0;
    this.jpegSeq = 0; this.jpegShown = 0;
    this.frames = 0; this.fpsShown = 0; this.fpsAt = performance.now();
    this.ready = null;
  }

  closeDecoders() {
    for (const d of [this.vdec, this.adec]) {
      try { if (d && d.state !== "closed") d.close(); } catch (_) { /* egal */ }
    }
  }

  setState(s, detail) {
    this.state = s;
    this.stateDetail = detail || "";
    this.hooks.onChange(this);
  }

  start(url, name) {
    this.stop(true);
    this.url = (url || "").trim();
    this.name = name || this.url;
    if (!this.url) { this.setState("empty"); return; }
    AudioOut.ensure();
    this.want = true;
    this.connect();
  }

  connect() {
    if (!this.want) return;
    this.reset();
    this.setState("connecting");
    let ws;
    try {
      ws = new WebSocket(this.hooks.helperWs());
    } catch (e) {
      this.setState("error", String(e));
      return;
    }
    ws.binaryType = "arraybuffer";
    this.ws = ws;
    ws.onopen = () => ws.send(JSON.stringify({ url: this.url, analyze: true, looping: true }));
    ws.onmessage = ev => {
      if (typeof ev.data === "string") this.onEvent(JSON.parse(ev.data));
      else this.onMedia(ev.data);
    };
    ws.onclose = () => {
      if (this.ws !== ws) return;
      this.ws = null;
      this.closeDecoders();
      // Helfer weg (z. B. neu gestartet): weiter versuchen, solange gewünscht
      if (this.want) {
        this.setState("reconnect");
        clearTimeout(this.retryTimer);
        this.retryTimer = setTimeout(() => this.connect(), 3000);
      }
    };
  }

  stop(silent) {
    this.want = false;
    clearTimeout(this.retryTimer);
    if (this.ws) { const ws = this.ws; this.ws = null; try { ws.close(); } catch (_) { /* egal */ } }
    this.reset();
    this.clearCanvas();
    this.stats = null;
    this.peaks = [0, 0];
    if (!silent) this.setState(this.url ? "stopped" : "empty");
  }

  send(obj) {
    if (this.ws && this.ws.readyState === 1) this.ws.send(JSON.stringify(obj));
  }

  // ---------- Ereignisse vom Helfer ----------
  onEvent(m) {
    switch (m.type) {
      case "ready":
        this.reset();
        this.ready = m;
        this.setState("playing");
        this.setupVideo(m.video);
        this.prepareAudio(m.audio);
        break;
      case "mode":
        if (m.video) this.videoMode = m.video;
        if (m.audio) this.audioMode = m.audio;
        this.hooks.onChange(this);
        break;
      case "tools":
        this.tools = m;
        break;
      case "stats":
        this.stats = m;
        this.hooks.onChange(this);
        break;
      case "alert":
        this.alerts.push(m);
        if (this.alerts.length > 50) this.alerts.shift();
        this.hooks.onAlert(this, m);
        break;
      case "error":
        this.setState(this.want ? "reconnect" : "error", m.message);
        this.hooks.onAlert(this, { ts: Date.now(), level: "error", code: "error", phase: "event", message: m.message, tool: "helper" });
        break;
      case "end":
        this.setState("ended");
        break;
    }
  }

  // ---------- Video ----------
  async setupVideo(track) {
    if (!track) return;
    const fallback = () => {
      this.videoMode = "ffmpeg";
      this.send({ cmd: "decode_video", max_width: Math.max(320, Math.min(1920, this.canvas.width || 1280)) });
      this.hooks.onChange(this);
    };
    if (!track.webcodec || typeof VideoDecoder === "undefined") { fallback(); return; }
    const config = {
      codec: track.webcodec,
      hardwareAcceleration: "prefer-hardware",
      optimizeForLatency: true,
    };
    if (track.width) { config.codedWidth = track.width; config.codedHeight = track.height; }
    if (track.description) config.description = b64ToBytes(track.description);
    // GPU bevorzugen; ohne passenden Hardware-Decoder entscheidet der Browser selbst
    let supported = false;
    for (const hw of ["prefer-hardware", "no-preference"]) {
      config.hardwareAcceleration = hw;
      try {
        if ((await VideoDecoder.isConfigSupported(config)).supported) { supported = true; break; }
      } catch (_) { /* nächster Versuch */ }
    }
    if (!supported) { fallback(); return; }
    this.videoHw = config.hardwareAcceleration;
    this.videoConfig = config;
    this.videoErrors = [];
    this.makeVideoDecoder(fallback);
    this.videoMode = "webcodecs";
    this.waitKey = true;
    this.hooks.onChange(this);
  }

  // WebCodecs schließt den Decoder bei kaputten Daten: neu anlegen und auf das nächste
  // Schlüsselbild warten. Erst bei Dauerfehlern (> 5 in 10 s) dekodiert der Helfer.
  makeVideoDecoder(fallback) {
    const dec = new VideoDecoder({
      output: frame => this.drawFrame(frame),
      error: e => {
        if (this.vdec !== dec) return;
        this.vdec = null;
        const now = Date.now();
        this.videoErrors = this.videoErrors.filter(x => now - x < 10000);
        this.videoErrors.push(now);
        this.hooks.onAlert(this, { ts: now, level: "warn", code: "browser_decode", phase: "event", message: String(e && e.message || e), tool: "browser" });
        if (this.videoErrors.length > 5) fallback();
        else if (this.ready) this.makeVideoDecoder(fallback);
      },
    });
    dec.configure(this.videoConfig);
    this.vdec = dec;
    this.waitKey = true;
  }

  drawFrame(img) {
    const c = this.canvas;
    const w = img.displayWidth || img.width, h = img.displayHeight || img.height;
    if (w && h && c.width && c.height) {
      const s = Math.min(c.width / w, c.height / h);
      const dw = Math.round(w * s), dh = Math.round(h * s);
      if (dw !== c.width || dh !== c.height) { this.g.fillStyle = "#000"; this.g.fillRect(0, 0, c.width, c.height); }
      this.g.drawImage(img, (c.width - dw) >> 1, (c.height - dh) >> 1, dw, dh);
      this.lastSize = [w, h];
    }
    if (img.close) img.close();
    this.frames++;
  }

  clearCanvas() {
    this.g.fillStyle = "#000";
    this.g.fillRect(0, 0, this.canvas.width, this.canvas.height);
  }

  resize() {
    const r = this.canvas.getBoundingClientRect();
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = Math.max(2, Math.round(r.width * dpr)), h = Math.max(2, Math.round(r.height * dpr));
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w; this.canvas.height = h;
      this.clearCanvas();
      if (this.videoMode && this.videoMode.startsWith("ffmpeg")) {
        this.send({ cmd: "decode_video", max_width: Math.max(320, Math.min(1920, w)) });
      }
    }
  }

  onMedia(buf) {
    if (buf.byteLength < HEADER) return;
    const dv = new DataView(buf);
    const kind = dv.getUint8(0);
    const key = (dv.getUint8(1) & 1) === 1;
    const pts = Number(dv.getBigInt64(4, true));
    const data = new Uint8Array(buf, HEADER);
    if (kind === KIND_VIDEO) {
      const dec = this.vdec;
      if (!dec || dec.state !== "configured") return;
      if (this.waitKey && !key) return;
      // Rückstau im Decoder: bis zum nächsten Schlüsselbild verwerfen
      if (dec.decodeQueueSize > 25) { this.waitKey = true; return; }
      this.waitKey = false;
      try {
        dec.decode(new EncodedVideoChunk({ type: key ? "key" : "delta", timestamp: pts, data }));
      } catch (e) { this.waitKey = true; }
    } else if (kind === KIND_JPEG) {
      const seq = ++this.jpegSeq;
      createImageBitmap(new Blob([data], { type: "image/jpeg" })).then(bmp => {
        if (seq < this.jpegShown) { bmp.close(); return; }
        this.jpegShown = seq;
        this.drawFrame(bmp);
      }).catch(() => {});
    } else if (kind === KIND_AUDIO) {
      this.onAudioPacket(data, pts);
    } else if (kind === KIND_PCM) {
      const pdv = new DataView(buf, HEADER);
      const rate = pdv.getUint32(0, true);
      const samples = new Float32Array(buf.slice(HEADER + 8));
      const n = samples.length >> 1;
      const l = new Float32Array(n), r = new Float32Array(n);
      for (let i = 0; i < n; i++) { l[i] = samples[2 * i]; r[i] = samples[2 * i + 1]; }
      this.playPcm([l, r], rate);
    }
  }

  // ---------- Audio ----------
  prepareAudio(track) {
    this.audioTrack = track || null;
    this.audioConfigured = false;
    if (!track) return;
    if (!track.webcodec || typeof AudioDecoder === "undefined") this.audioFallback();
  }

  audioFallback() {
    if (this.audioMode === "ffmpeg") return;
    this.audioMode = "ffmpeg";
    this.audioConfigured = true;
    this.send({ cmd: "decode_audio" });
    this.hooks.onChange(this);
  }

  async onAudioPacket(data, pts) {
    const tr = this.audioTrack;
    if (!tr || this.audioMode === "ffmpeg") return;
    if (!this.audioConfigured) {
      this.audioConfigured = true; // nur einmal versuchen
      const adts = data.length > 2 && data[0] === 0xff && (data[1] & 0xf0) === 0xf0;
      const config = { codec: tr.webcodec, sampleRate: tr.sample_rate || 48000, numberOfChannels: tr.channels || 2 };
      if (tr.description && !adts) config.description = b64ToBytes(tr.description);
      try {
        const sup = await AudioDecoder.isConfigSupported(config);
        if (!sup.supported) { this.audioFallback(); return; }
      } catch (_) { this.audioFallback(); return; }
      const dec = new AudioDecoder({
        output: ad => this.onAudioData(ad),
        error: () => { if (this.adec === dec) { this.adec = null; this.audioFallback(); } },
      });
      dec.configure(config);
      this.adec = dec;
      this.audioMode = "webcodecs";
      this.hooks.onChange(this);
    }
    const dec = this.adec;
    if (!dec || dec.state !== "configured") return;
    try {
      dec.decode(new EncodedAudioChunk({ type: "key", timestamp: pts, data }));
    } catch (_) { /* einzelnes Paket verwerfen */ }
  }

  onAudioData(ad) {
    const chs = Math.min(ad.numberOfChannels, 2);
    const out = [];
    for (let c = 0; c < chs; c++) {
      const buf = new Float32Array(ad.numberOfFrames);
      try {
        ad.copyTo(buf, { planeIndex: c, format: "f32-planar" });
      } catch (_) {
        ad.close();
        return;
      }
      out.push(buf);
    }
    const rate = ad.sampleRate;
    ad.close();
    if (out.length === 1) out.push(out[0]);
    this.playPcm(out, rate);
  }

  playPcm(channels, rate) {
    // Pegel immer messen (auch stumm), Wiedergabe nur mit Lautstärke > 0
    for (let c = 0; c < 2; c++) {
      let p = 0;
      const d = channels[c];
      for (let i = 0; i < d.length; i++) { const v = Math.abs(d[i]); if (v > p) p = v; }
      this.peaks[c] = Math.max(this.peaks[c] * 0.9, p);
    }
    const ctx = AudioOut.ctx;
    if (!ctx || this.muted || this.volume <= 0 || ctx.state !== "running") { this.nextAudio = 0; return; }
    if (!this.gain) {
      this.gain = ctx.createGain();
      this.gain.connect(ctx.destination);
    }
    this.gain.gain.value = this.volume;
    const len = channels[0].length;
    if (!len) return;
    const ab = ctx.createBuffer(2, len, rate);
    ab.copyToChannel(channels[0], 0);
    ab.copyToChannel(channels[1], 1);
    const now = ctx.currentTime;
    // kleiner Puffer gegen Aussetzer, Obergrenze gegen wachsende Verzögerung
    if (this.nextAudio < now + 0.03) this.nextAudio = now + 0.12;
    if (this.nextAudio > now + 0.6) return;
    const src = ctx.createBufferSource();
    src.buffer = ab;
    src.connect(this.gain);
    src.start(this.nextAudio);
    this.nextAudio += ab.duration;
  }

  setVolume(v) {
    this.volume = Math.max(0, Math.min(1, v));
    if (this.gain) this.gain.gain.value = this.volume;
    if (this.volume > 0 && this.muted) this.muted = false;
    AudioOut.ensure();
    this.hooks.onChange(this);
  }

  toggleMute() {
    this.muted = !this.muted;
    if (!this.muted && this.volume === 0) this.volume = 0.8;
    this.nextAudio = 0;
    AudioOut.ensure();
    this.hooks.onChange(this);
  }

  // Für die Anzeige: Pegel (0..1, logarithmisch) und gemessene Bildrate
  meterLevels() {
    const out = this.peaks.map(p => {
      const db = p > 0 ? 20 * Math.log10(p) : -90;
      return Math.max(0, Math.min(1, (db + 60) / 60));
    });
    this.peaks = this.peaks.map(p => p * 0.85);
    return out;
  }

  fps() {
    const now = performance.now();
    if (now - this.fpsAt >= 1000) {
      this.fpsShown = Math.round(this.frames * 1000 / (now - this.fpsAt));
      this.frames = 0;
      this.fpsAt = now;
    }
    return this.fpsShown;
  }
}
