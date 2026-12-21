// Bestätigungsseite des Helfers: lässt einen Controller (Origin) zu.
"use strict";
document.addEventListener("DOMContentLoaded", () => {
  const origin = new URLSearchParams(location.search).get("origin") || "";
  document.getElementById("origin").textContent = origin;
  document.getElementById("no").onclick = () => window.close();
  document.getElementById("yes").onclick = async () => {
    const msg = document.getElementById("msg");
    try {
      const r = await fetch("/api/pair", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ origin }) });
      if (!r.ok) throw new Error(await r.text());
      msg.className = "muted";
      msg.textContent = "Zugelassen. Dieses Fenster kann geschlossen werden. / Allowed. You can close this window.";
      setTimeout(() => window.close(), 1500);
    } catch (e) {
      msg.textContent = String(e.message || e);
    }
  };
});
