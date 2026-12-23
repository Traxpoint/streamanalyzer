// Wiedergabe mit VLC: für alle Systeme ohne Helfer-Paket (nicht Debian/Ubuntu).
// Die Seite erzeugt eine kleine .xspf-Datei mit der Adresse der Quelle; VLC öffnet sie und empfängt
// den Strom direkt. XSPF statt M3U, weil .m3u unter macOS (Musik) und Windows (Medienwiedergabe) oft
// mit einem anderen Programm verknüpft ist.
"use strict";

const Vlc = {
  DOWNLOAD_URL: "https://www.videolan.org/vlc/",

  // Helfer-Pakete gibt es nur für Debian/Ubuntu; die Distribution verrät der Browser nicht zuverlässig.
  helperPlatform(ua) { return /Linux/.test(ua) && !/Android|CrOS/.test(ua); },

  isMulticast(host) {
    const m = /^(\d+)\.\d+\.\d+\.\d+$/.exec(host);
    return m ? +m[1] >= 224 && +m[1] <= 239 : /^\[ff/i.test(host);
  },

  // Übersetzt eine Quell-Adresse (FFmpeg-Schreibweise) für VLC: { url, options }.
  // Wirft einen Fehler mit code "vlc_unsupported", wenn VLC 3 das Protokoll nicht beherrscht.
  convert(src) {
    src = src.trim();
    if (src.startsWith("/")) return { url: "file://" + src.split("/").map(encodeURIComponent).join("/"), options: [] };
    const m = /^([a-z][a-z0-9+.-]*):\/\/([^/?#]*)([^?]*)(?:\?(.*))?$/i.exec(src);
    const scheme = m ? m[1].toLowerCase() : "";
    const query = (m && m[4] || "").split("&").filter(Boolean).map(p => {
      const i = p.indexOf("=");
      return i < 0 ? [p, ""] : [p.slice(0, i), p.slice(i + 1)];
    });
    const get = k => (query.find(q => q[0] === k) || [])[1];
    switch (scheme) {
      case "udp":
      case "rtp": {
        const at = m[2].lastIndexOf("@");
        const hp = /^(\[[^\]]*\]|[^:]*)(?::(\d+))?$/.exec(m[2].slice(at + 1)) || [];
        const host = hp[1] || "";
        const port = get("localport") || get("localrtpport") || hp[2] || (scheme === "rtp" ? "5004" : "1234");
        // FFmpeg empfängt bei Unicast auf allen Adressen des PCs, VLC nur auf der angegebenen
        const group = Vlc.isMulticast(host) ? host : "";
        // Quellengebundenes Multicast (SSM): Absender steht bei VLC vor dem @
        const ssm = group ? (get("sources") || m[2].slice(0, Math.max(at, 0))).split(",")[0] : "";
        return { url: `${scheme}://${ssm}@${group}:${port}`, options: [] };
      }
      case "srt": {
        const q = [];
        for (const [k, v] of query) {
          // FFmpeg rechnet in Mikrosekunden, VLC in Millisekunden
          if (["latency", "rcvlatency", "tsbpddelay"].includes(k)) q.push("latency=" + Math.round(+v / 1000));
          else if (k === "pbkeylen") q.push("key-length=" + v);
          else if (["mode", "passphrase", "streamid"].includes(k)) q.push(k + "=" + v);
        }
        return { url: `srt://${m[2]}` + (q.length ? "?" + q.join("&") : ""), options: [] };
      }
      case "rtsp": {
        // "?tcp" ist eine FFmpeg-Angabe, kein Teil der Adresse
        const flags = ["tcp", "udp", "udp_multicast", "http"];
        const rest = query.filter(q => !(q[1] === "" && flags.includes(q[0]))).map(q => q.join("=")).join("&");
        const tcp = query.some(q => q[0] === "tcp" && q[1] === "");
        return { url: `rtsp://${m[2]}${m[3]}` + (rest ? "?" + rest : ""), options: tcp ? ["rtsp-tcp"] : [] };
      }
      case "http":
      case "https":
      case "file":
        return { url: src, options: [] };
      default:
        throw Object.assign(new Error("VLC: " + (scheme || src)), { code: "vlc_unsupported" });
    }
  },

  // Einschränkung, auf die der Nutzer hingewiesen wird (Schlüssel aus i18n.js), sonst ""
  note(url, ua) {
    if (/^rtsp:/.test(url) && Vlc.helperPlatform(ua)) return "vlc.rtsp"; // Debian/Ubuntu: VLC ohne live555
    if (/^srt:.*[?&]mode=listener/.test(url)) return "vlc.srtlistener"; // erst ab VLC 3.0.24
    return "";
  },

  xspf(src, name) {
    const esc = s => String(s).replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
    const v = Vlc.convert(src);
    const opts = v.options.map(o => `<vlc:option>${esc(o)}</vlc:option>`).join("");
    return `<?xml version="1.0" encoding="UTF-8"?>
<playlist version="1" xmlns="http://xspf.org/ns/0/" xmlns:vlc="http://www.videolan.org/vlc/playlist/ns/0/">
 <trackList>
  <track>
   <location>${esc(v.url)}</location>
   <title>${esc(name || src)}</title>
   <extension application="http://www.videolan.org/vlc/playlist/0">${opts}</extension>
  </track>
 </trackList>
</playlist>
`;
  },

  fileName(name) {
    const s = (name || "").normalize("NFKD").replace(/[\u0300-\u036f]/g, "").replace(/[^A-Za-z0-9._-]+/g, "-").replace(/^[-.]+|[-.]+$/g, "").slice(0, 60);
    return "vlc-" + (s || "stream") + ".xspf";
  },

  // Übergibt die Quelle an VLC (Datei-Download) und liefert die Adresse in VLC-Schreibweise.
  open(src, name) {
    const blob = new Blob([Vlc.xspf(src, name)], { type: "application/xspf+xml" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = Vlc.fileName(name);
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 60000);
    return Vlc.convert(src).url;
  },
};

if (typeof module !== "undefined") module.exports = Vlc; // für die Tests (test/vlc.test.js)
