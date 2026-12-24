// Brücke zwischen der Controller-Seite und der Erweiterung. Läuft nur auf Seiten, die der Nutzer
// in der Erweiterung zugelassen hat. Die Seite kann damit nur den Status abfragen und den Helfer
// starten – die Erweiterung prüft den Origin bei jeder Nachricht erneut.
(async () => {
  // Das Muster des Brückenskripts kennt keine Ports: andere Dienste auf demselben Rechner erfahren nichts
  const { controllers = [] } = await chrome.storage.local.get("controllers");
  if (!controllers.includes(location.origin.toLowerCase())) return;
  const VERSION = chrome.runtime.getManifest().version;
  document.documentElement.dataset.saExtension = VERSION;
  window.addEventListener("message", ev => {
    if (ev.source !== window || ev.origin !== location.origin) return;
    const m = ev.data;
    if (!m || m.sa !== "ext-req" || typeof m.cmd !== "string") return;
    chrome.runtime.sendMessage({ cmd: m.cmd }).then(
      r => window.postMessage({ sa: "ext-res", id: m.id, result: r }, location.origin),
      () => window.postMessage({ sa: "ext-res", id: m.id, result: { ok: false, error: "helper_error" } }, location.origin),
    );
  });
  window.postMessage({ sa: "ext-hello", version: VERSION }, location.origin);
})();
