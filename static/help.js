// Hilfe (F1): Bedienung und Info, Deutsch und Englisch.
// Der Inhalt ist fest im Programm (keine Fremddaten) und wird per innerHTML gesetzt;
// die Info-Werte (Version, Helfer, Browser) werden per textContent eingetragen.
"use strict";

const HELP = {
  de: {
    title: "Hilfe",
    sections: [
      ["overview", "Überblick", `
<p><b>StreamAnalyzer</b> zeigt bis zu sechs Videoströme gleichzeitig im Browser und prüft sie laufend auf Fehler.</p>
<ul>
<li>Die <b>Ströme</b> empfängt der <b>Helfer</b> auf diesem PC direkt von der Quelle. Der Controller ist nie im Datenweg.</li>
<li>Der <b>Browser</b> dekodiert auf der Grafikkarte (WebCodecs). Formate, die der Browser nicht kann, dekodiert der Helfer mit FFmpeg – wenn möglich ebenfalls auf der GPU.</li>
<li>Der <b>Controller</b> liefert Anmeldung, Quellenliste, gespeicherte Ansichten und das zentrale Protokoll.</li>
<li>Die <b>Firefox-Erweiterung</b> startet den Helfer bei Bedarf von selbst.</li>
<li>Den Helfer gibt es für <b>Debian 13</b> und <b>Ubuntu 24.04</b>. Auf allen anderen Systemen läuft die Wiedergabe mit <b>VLC</b>.</li>
</ul>`],
      ["start", "Erste Schritte", `
<ol>
<li><b>Anmelden</b> mit Benutzer und Passwort. Bei der ersten Anmeldung wird ein eigenes Passwort verlangt (zweimal eingeben). Das Augensymbol zeigt die Eingabe im Klartext.</li>
<li>Oben rechts steht der Zustand des Helfers:
  <ul>
  <li><span class="pill ok">Helfer verbunden</span> – alles bereit.</li>
  <li><span class="pill bad">Helfer nicht erreichbar</span> – das Hinweisband zeigt, wie es weitergeht: Helfer starten, installieren oder den Controller im Helfer zulassen.</li>
  </ul></li>
<li><b>Anzahl der Fenster</b> wählen (1, 2, 4 oder 6).</li>
<li>In einem Fenster unten eine <b>Quelle</b> auswählen oder eine Adresse eingeben und <b>Abspielen</b> drücken.</li>
</ol>
<p>Die Anordnung (Fenster, Quellen, Lautstärke) wird je Benutzer gespeichert und beim nächsten Mal wiederhergestellt.</p>`],
      ["tiles", "Fenster bedienen", `
<p>Jedes Fenster hat eigene Bedienelemente:</p>
<table>
<tr><td><span class="hk" data-icon="play"></span></td><td><b>Abspielen</b> – startet die eingetragene Quelle (oder Eingabetaste im Adressfeld).</td></tr>
<tr><td><span class="hk" data-icon="stop"></span></td><td><b>Stoppen</b> – beendet den Empfang dieses Fensters.</td></tr>
<tr><td>VLC</td><td><b>In VLC öffnen</b> – übergibt die Quelle an VLC (siehe unten) und beendet die Wiedergabe in diesem Fenster.</td></tr>
<tr><td><span class="hk" data-icon="volume"></span></td><td><b>Ton an/aus</b> – Taste <kbd>M</kbd>, wenn das Fenster ausgewählt ist.</td></tr>
<tr><td>Regler</td><td><b>Lautstärke</b> dieses Fensters. Jedes Fenster hat seine eigene Lautstärke; die Pegelanzeige rechts läuft auch bei stummem Ton.</td></tr>
<tr><td><span class="hk" data-icon="info"></span></td><td><b>Details und Messwerte</b> ein- und ausblenden.</td></tr>
<tr><td><span class="hk" data-icon="fullscreen"></span></td><td><b>Vollbild</b> – auch per Doppelklick auf das Bild. Beenden mit <kbd>Esc</kbd>.</td></tr>
</table>
<p>Oben im Fenster stehen Name und Zustand: <i>Verbinde …</i>, <i>Läuft</i>, <i>Neuer Versuch …</i> (Live-Quelle wird automatisch neu verbunden), <i>Gestoppt</i>, <i>Ende</i> (Datei zu Ende), <i>Fehler</i>.
Die letzte Auffälligkeit wird als farbige Zeile im Bild eingeblendet.</p>`],
      ["sources", "Quellen und Formate", `
<p>Administratoren pflegen die Quellenliste über <b>Quellen</b> oben (Name, Gruppe, Adresse). Alle anderen wählen aus der Liste oder geben eine Adresse direkt ein.</p>
<table>
<tr><td>UDP / Multicast</td><td><code>udp://@239.1.1.1:5000</code></td></tr>
<tr><td>RTP</td><td><code>rtp://@239.1.1.1:5004</code></td></tr>
<tr><td>SRT (Anrufer)</td><td><code>srt://10.0.0.5:9000</code></td></tr>
<tr><td>SRT (Empfänger)</td><td><code>srt://:9000?mode=listener</code></td></tr>
<tr><td>RTSP</td><td><code>rtsp://kamera/stream</code></td></tr>
<tr><td>HLS / HTTP</td><td><code>https://server/live.m3u8</code></td></tr>
</table>
<p>Typische Formate: H.264, HEVC, MPEG-2, VP9, AV1, ProRes, JPEG 2000 mit AAC, MP2, AC-3, Opus, PCM – in MPEG-TS, MP4, MKV und weiteren Containern.</p>`],
      ["details", "Details und Messwerte", `
<table>
<tr><td>Format</td><td>Container und Übertragungsweg.</td></tr>
<tr><td>Video / Audio</td><td>Codec, Auflösung, Bildrate, Bittiefe, HDR-Art, Tonvariante (z. B. Dolby Atmos), Kanäle, Abtastrate. „Nicht abspielbar“: erkannt, aber ohne Decoder (z. B. MPEG-H 3D Audio).</td></tr>
<tr><td>Bitrate</td><td>aktuelle Datenrate des Stroms.</td></tr>
<tr><td>Dekodierung</td><td><code>webcodecs</code> = Browser (GPU). <code>ffmpeg:vaapi</code>, <code>ffmpeg:cuda</code> = Helfer auf der GPU. <code>ffmpeg:sw</code> = Helfer in Software (mehr CPU-Last).</td></tr>
<tr><td>GOP</td><td>Abstand der Schlüsselbilder.</td></tr>
<tr><td>Beschädigte Pakete</td><td>vom Demuxer als fehlerhaft markierte Pakete.</td></tr>
<tr><td>Verworfen</td><td>Bilder, die verworfen wurden, weil der PC nicht nachkam.</td></tr>
<tr><td>Dekodierfehler</td><td>Fehler beim Dekodieren (Bildfehler, Klötzchen).</td></tr>
<tr><td>Zeitsprünge</td><td>Sprünge im Zeitstempel (Diskontinuitäten).</td></tr>
<tr><td>Prüfung</td><td>aktive Prüfwerkzeuge: FFmpeg, bei MPEG-TS über UDP/RTP zusätzlich TSDuck (falls installiert).</td></tr>
</table>`],
      ["analysis", "Analyse und Protokoll", `
<p>Jeder Strom wird laufend geprüft. Auffälligkeiten erscheinen im Fenster, im <b>Protokoll</b> und – beim Controller – im zentralen Protokoll aller Nutzer.</p>
<table>
<tr><td>Aussetzer</td><td>2 s lang keine Daten.</td></tr>
<tr><td>Neuer Versuch</td><td>Live-Quelle wird neu verbunden.</td></tr>
<tr><td>Beschädigt</td><td>fehlerhafte Pakete.</td></tr>
<tr><td>Dekodierfehler</td><td>Bild- oder Tonfehler beim Dekodieren.</td></tr>
<tr><td>Zeitsprung</td><td>Diskontinuität im Zeitstempel.</td></tr>
<tr><td>Schwarzbild</td><td>mindestens 2 s fast schwarzes Bild.</td></tr>
<tr><td>Standbild</td><td>mindestens 3 s unverändertes Bild.</td></tr>
<tr><td>Stille</td><td>mindestens 5 s Ton unter −60 dBFS.</td></tr>
<tr><td>Übersteuerung</td><td>Ton erreicht 0 dBFS.</td></tr>
<tr><td>Bitratenabfall</td><td>Datenrate fällt unter die Hälfte des Mittels.</td></tr>
<tr><td>Auflösungswechsel</td><td>Bildgröße hat sich geändert.</td></tr>
<tr><td>TSDuck CC / PCR</td><td>Continuity-Fehler bzw. PCR-Jitter nach ETR 290 (nur MPEG-TS über UDP/RTP, TSDuck nötig).</td></tr>
</table>
<p>Zustände wie Schwarzbild oder Stille werden mit <i>Beginn</i> und <i>Ende</i> protokolliert.</p>
<p><b>Protokoll</b> oben öffnet die Liste. Die Zahl am Knopf zeigt neue Meldungen.</p>
<ul>
<li><b>Filter</b>: alle Meldungen, nur Warnungen und Fehler oder nur Fehler.</li>
<li><b>Gespeichertes laden</b>: Meldungen des heutigen Tages aus der Protokolldatei (auf dem PC bzw. zentral beim Controller; 30 Tage).</li>
<li><b>CSV</b>: Liste als Tabelle exportieren.</li>
<li><b>Leeren</b>: leert nur die Anzeige, nicht die gespeicherten Dateien.</li>
</ul>`],
      ["keys", "Tastenkürzel", `
<table>
<tr><td><kbd>F1</kbd></td><td>diese Hilfe öffnen / schließen</td></tr>
<tr><td><kbd>Esc</kbd></td><td>Hilfe, Dialog oder Vollbild schließen</td></tr>
<tr><td><kbd>M</kbd></td><td>Ton des ausgewählten Fensters an/aus</td></tr>
<tr><td><kbd>Eingabe</kbd></td><td>im Adressfeld: Quelle abspielen</td></tr>
<tr><td>Doppelklick</td><td>auf das Bild: Vollbild</td></tr>
</table>`],
      ["helper", "Helfer und Erweiterung", `
<p>Der Helfer läuft auf diesem PC und ist nur von hier aus erreichbar (<code>127.0.0.1:8765</code>). Er spielt nur für Controller ab, die dort zugelassen sind.</p>
<ul>
<li><b>Mit Erweiterung</b>: Im Symbol der Erweiterung den Controller zulassen. Danach startet die Seite den Helfer selbst; im Popup lässt er sich auch starten und beenden.</li>
<li><b>Ohne Erweiterung</b>: Im Hinweisband <b>Helfer starten</b> wählen und dem Browser erlauben, StreamAnalyzer zu öffnen. Mit „immer erlauben“ startet der Helfer beim nächsten Mal von selbst. Danach einmal <b>Controller im Helfer zulassen</b>.</li>
<li><b>Noch nicht installiert</b>: <b>Helfer installieren</b> zeigt das passende Paket und den Befehl dazu.</li>
<li>Chrome und Edge fragen einmal nach dem <b>Zugriff auf lokale Netzwerkgeräte</b> – bitte zulassen.</li>
</ul>`],
      ["vlc", "Wiedergabe mit VLC", `
<p>Unter Windows, macOS und anderen Linux-Distributionen spielt <b>VLC</b> (<code>www.videolan.org/vlc</code>) die Quelle ab.</p>
<ol>
<li>VLC installieren.</li>
<li>Quelle wählen und <b>▶</b> oder <b>VLC</b> drücken. Der Browser lädt eine kleine <code>.xspf</code>-Datei.</li>
<li>Datei öffnen, VLC startet. Tipp: im Browser „Dateien dieses Typs immer öffnen“ wählen.</li>
</ol>
<p>Kein Bild? VLC in der Firewall zulassen, oder die im Fenster angezeigte Adresse in VLC unter <i>Medien, Netzwerkstream öffnen</i> eintragen.
RTSP geht nicht mit dem VLC aus den Paketquellen von Debian und Ubuntu, SRT mit <code>mode=listener</code> erst ab VLC 3.0.24, RIST und RTSPS gar nicht.
Analyse, Protokoll und das Fensterraster gibt es nur mit dem Helfer.</p>`],
      ["trouble", "Fehlersuche", `
<table>
<tr><td>Helfer nicht erreichbar</td><td><b>Helfer starten</b> im Hinweisband; in Chrome/Edge den Zugriff auf lokale Netzwerkgeräte erlauben.</td></tr>
<tr><td>Controller nicht zugelassen</td><td>In der Erweiterung zulassen oder <b>Controller im Helfer zulassen</b>.</td></tr>
<tr><td>Verbinde … bleibt stehen</td><td>Adresse prüfen; bei Multicast VLAN, IGMP und Firewall des PCs.</td></tr>
<tr><td>Bild ruckelt, hohe CPU-Last</td><td>In den Details steht <code>ffmpeg:sw</code>: Grafikbeschleunigung im Browser einschalten, Grafiktreiber installieren.</td></tr>
<tr><td>Kein Ton</td><td>Ton des Fensters einschalten, Lautstärke prüfen; einmal in die Seite klicken (Browser erlauben Ton erst nach einer Bedienung).</td></tr>
<tr><td>Klötzchen, Dekodierfehler</td><td>Protokoll ansehen: beschädigte Pakete oder CC-Fehler deuten auf Paketverlust im Netz.</td></tr>
</table>
<p>Ausführliche Anleitung: <code>docs/ANLEITUNG.md</code> im Repository bzw. im Paket.</p>
<p>Hilfe und Kontakt: <a href="https://github.com/Traxpoint/streamanalyzer" target="_blank" rel="noopener noreferrer">github.com/Traxpoint/streamanalyzer</a></p>`],
    ],
    info: "Info", version: "Version", mode: "Betriebsart", modeController: "Controller", modeHelper: "Helfer (lokal)",
    helper: "Helfer", helperUrl: "Adresse des Helfers", browser: "Browser", webcodecs: "WebCodecs (GPU-Dekodierung)",
    extension: "Browser-Erweiterung", yes: "ja", no: "nein", notFound: "nicht gefunden", connected: "verbunden",
    notConnected: "nicht verbunden", user: "Angemeldet als",
    license: "Lizenz: GPL-3.0-or-later. Enthält FFmpeg (LGPL/GPL). Quelltext: github.com/Traxpoint/streamanalyzer",
    close: "Schließen",
  },
  en: {
    title: "Help",
    sections: [
      ["overview", "Overview", `
<p><b>StreamAnalyzer</b> shows up to six video streams at once in the browser and checks them continuously for faults.</p>
<ul>
<li>The <b>helper</b> on this PC receives the <b>streams</b> directly from the source. The controller is never in the data path.</li>
<li>The <b>browser</b> decodes on the graphics card (WebCodecs). Formats the browser cannot handle are decoded by the helper with FFmpeg – on the GPU where possible.</li>
<li>The <b>controller</b> provides sign-in, the source list, saved views and the central log.</li>
<li>The <b>Firefox extension</b> starts the helper automatically when needed.</li>
<li>The helper is available for <b>Debian 13</b> and <b>Ubuntu 24.04</b>. All other systems play with <b>VLC</b>.</li>
</ul>`],
      ["start", "Getting started", `
<ol>
<li><b>Sign in</b> with user and password. On first sign-in you must set your own password (enter it twice). The eye icon shows what you typed.</li>
<li>The helper state is shown at the top:
  <ul>
  <li><span class="pill ok">Helper connected</span> – ready.</li>
  <li><span class="pill bad">Helper not reachable</span> – the banner shows what to do: start the helper, install it or allow this controller in the helper.</li>
  </ul></li>
<li>Choose the <b>number of windows</b> (1, 2, 4 or 6).</li>
<li>In a window, pick a <b>source</b> or type an address and press <b>Play</b>.</li>
</ol>
<p>The arrangement (windows, sources, volume) is saved per user and restored next time.</p>`],
      ["tiles", "Using the windows", `
<p>Each window has its own controls:</p>
<table>
<tr><td><span class="hk" data-icon="play"></span></td><td><b>Play</b> – starts the source entered (or Enter in the address field).</td></tr>
<tr><td><span class="hk" data-icon="stop"></span></td><td><b>Stop</b> – ends reception for this window.</td></tr>
<tr><td>VLC</td><td><b>Open in VLC</b> – hands the source to VLC (see below) and stops playback in this window.</td></tr>
<tr><td><span class="hk" data-icon="volume"></span></td><td><b>Sound on/off</b> – key <kbd>M</kbd> when the window is selected.</td></tr>
<tr><td>Slider</td><td><b>Volume</b> of this window. Each window has its own volume; the level meter keeps running while muted.</td></tr>
<tr><td><span class="hk" data-icon="info"></span></td><td>Show/hide <b>details and measurements</b>.</td></tr>
<tr><td><span class="hk" data-icon="fullscreen"></span></td><td><b>Full screen</b> – also by double-clicking the picture. Leave with <kbd>Esc</kbd>.</td></tr>
</table>
<p>The top of each window shows name and state: <i>Connecting …</i>, <i>Playing</i>, <i>Retrying …</i> (live sources reconnect automatically), <i>Stopped</i>, <i>Ended</i> (file finished), <i>Error</i>.
The latest finding is shown as a coloured line in the picture.</p>`],
      ["sources", "Sources and formats", `
<p>Administrators maintain the source list via <b>Sources</b> (name, group, address). Everyone else picks from the list or types an address.</p>
<table>
<tr><td>UDP / multicast</td><td><code>udp://@239.1.1.1:5000</code></td></tr>
<tr><td>RTP</td><td><code>rtp://@239.1.1.1:5004</code></td></tr>
<tr><td>SRT (caller)</td><td><code>srt://10.0.0.5:9000</code></td></tr>
<tr><td>SRT (listener)</td><td><code>srt://:9000?mode=listener</code></td></tr>
<tr><td>RTSP</td><td><code>rtsp://camera/stream</code></td></tr>
<tr><td>HLS / HTTP</td><td><code>https://server/live.m3u8</code></td></tr>
</table>
<p>Typical formats: H.264, HEVC, MPEG-2, VP9, AV1, ProRes, JPEG 2000 with AAC, MP2, AC-3, Opus, PCM – in MPEG-TS, MP4, MKV and other containers.</p>`],
      ["details", "Details and measurements", `
<table>
<tr><td>Format</td><td>container and transport.</td></tr>
<tr><td>Video / Audio</td><td>codec, resolution, frame rate, bit depth, HDR type, audio variant (e.g. Dolby Atmos), channels, sample rate. “Not playable”: detected, but no decoder (e.g. MPEG-H 3D Audio).</td></tr>
<tr><td>Bitrate</td><td>current data rate.</td></tr>
<tr><td>Decoding</td><td><code>webcodecs</code> = browser (GPU). <code>ffmpeg:vaapi</code>, <code>ffmpeg:cuda</code> = helper on the GPU. <code>ffmpeg:sw</code> = helper in software (more CPU load).</td></tr>
<tr><td>GOP</td><td>key frame interval.</td></tr>
<tr><td>Corrupt packets</td><td>packets flagged as damaged by the demuxer.</td></tr>
<tr><td>Dropped</td><td>frames dropped because the PC could not keep up.</td></tr>
<tr><td>Decode errors</td><td>errors while decoding (artefacts, blocks).</td></tr>
<tr><td>Discontinuities</td><td>jumps in the timestamps.</td></tr>
<tr><td>Checks</td><td>active tools: FFmpeg, plus TSDuck for MPEG-TS over UDP/RTP (if installed).</td></tr>
</table>`],
      ["analysis", "Analysis and log", `
<p>Every stream is checked continuously. Findings appear in the window, in the <b>log</b> and – with a controller – in the central log of all users.</p>
<table>
<tr><td>Stall</td><td>no data for 2 s.</td></tr>
<tr><td>Reconnect</td><td>live source is being reconnected.</td></tr>
<tr><td>Corrupt</td><td>damaged packets.</td></tr>
<tr><td>Decode error</td><td>picture or sound errors while decoding.</td></tr>
<tr><td>Discontinuity</td><td>jump in the timestamps.</td></tr>
<tr><td>Black</td><td>at least 2 s of almost black picture.</td></tr>
<tr><td>Freeze</td><td>at least 3 s of unchanged picture.</td></tr>
<tr><td>Silence</td><td>at least 5 s of sound below −60 dBFS.</td></tr>
<tr><td>Clipping</td><td>sound reaches 0 dBFS.</td></tr>
<tr><td>Bitrate drop</td><td>data rate below half of the average.</td></tr>
<tr><td>Resolution change</td><td>picture size changed.</td></tr>
<tr><td>TSDuck CC / PCR</td><td>continuity errors or PCR jitter per ETR 290 (MPEG-TS over UDP/RTP only, needs TSDuck).</td></tr>
</table>
<p>Conditions such as black or silence are logged with <i>start</i> and <i>end</i>.</p>
<p><b>Log</b> at the top opens the list. The number on the button shows new entries.</p>
<ul>
<li><b>Filter</b>: all, warnings and errors, or errors only.</li>
<li><b>Load saved</b>: today's entries from the log file (on this PC or centrally on the controller; 30 days).</li>
<li><b>CSV</b>: export the list as a table.</li>
<li><b>Clear</b>: clears the view only, not the saved files.</li>
</ul>`],
      ["keys", "Keyboard shortcuts", `
<table>
<tr><td><kbd>F1</kbd></td><td>open / close this help</td></tr>
<tr><td><kbd>Esc</kbd></td><td>close help, dialog or full screen</td></tr>
<tr><td><kbd>M</kbd></td><td>sound of the selected window on/off</td></tr>
<tr><td><kbd>Enter</kbd></td><td>in the address field: play the source</td></tr>
<tr><td>Double-click</td><td>on the picture: full screen</td></tr>
</table>`],
      ["helper", "Helper and extension", `
<p>The helper runs on this PC and is only reachable from here (<code>127.0.0.1:8765</code>). It only plays for controllers allowed there.</p>
<ul>
<li><b>With the extension</b>: allow the controller in the extension's popup. The page then starts the helper by itself; the popup can also start and stop it.</li>
<li><b>Without the extension</b>: choose <b>Start helper</b> in the banner and allow the browser to open StreamAnalyzer. With “always allow” the helper starts by itself next time. Then choose <b>Allow this controller in the helper</b> once.</li>
<li><b>Not installed yet</b>: <b>Install helper</b> shows the right package and the command for it.</li>
<li>Chrome and Edge ask once for <b>access to local network devices</b> – please allow it.</li>
</ul>`],
      ["vlc", "Playback with VLC", `
<p>On Windows, macOS and other Linux distributions <b>VLC</b> (<code>www.videolan.org/vlc</code>) plays the source.</p>
<ol>
<li>Install VLC.</li>
<li>Choose a source and press <b>▶</b> or <b>VLC</b>. The browser downloads a small <code>.xspf</code> file.</li>
<li>Open the file and VLC starts. Tip: choose “Always open files of this type” in the browser.</li>
</ol>
<p>No picture? Allow VLC in the firewall, or enter the address shown in the window in VLC under <i>Media, Open Network Stream</i>.
RTSP does not work with the VLC from the Debian and Ubuntu repositories, SRT with <code>mode=listener</code> needs VLC 3.0.24, RIST and RTSPS do not work at all.
Analysis, log and the window grid need the helper.</p>`],
      ["trouble", "Troubleshooting", `
<table>
<tr><td>Helper not reachable</td><td>Choose <b>Start helper</b> in the banner; in Chrome/Edge allow access to local network devices.</td></tr>
<tr><td>Controller not allowed</td><td>Allow it in the extension or use <b>Allow this controller in the helper</b>.</td></tr>
<tr><td>Stuck at Connecting …</td><td>Check the address; for multicast check VLAN, IGMP and the PC's firewall.</td></tr>
<tr><td>Stuttering, high CPU load</td><td>Details show <code>ffmpeg:sw</code>: enable graphics acceleration in the browser, install GPU drivers.</td></tr>
<tr><td>No sound</td><td>Unmute the window, check the volume; click into the page once (browsers allow sound only after an interaction).</td></tr>
<tr><td>Blocks, decode errors</td><td>Check the log: corrupt packets or CC errors point to packet loss in the network.</td></tr>
</table>
<p>Full guide: <code>docs/ANLEITUNG.md</code> in the repository and the helper package (German).</p>
<p>Help and contact: <a href="https://github.com/Traxpoint/streamanalyzer" target="_blank" rel="noopener noreferrer">github.com/Traxpoint/streamanalyzer</a></p>`],
    ],
    info: "About", version: "Version", mode: "Mode", modeController: "Controller", modeHelper: "Helper (local)",
    helper: "Helper", helperUrl: "Helper address", browser: "Browser", webcodecs: "WebCodecs (GPU decoding)",
    extension: "Browser extension", yes: "yes", no: "no", notFound: "not found", connected: "connected",
    notConnected: "not connected", user: "Signed in as",
    license: "License: GPL-3.0-or-later. Contains FFmpeg (LGPL/GPL). Source: github.com/Traxpoint/streamanalyzer",
    close: "Close",
  },
};

// Öffnet bzw. schließt die Hilfe. info(): liefert die aktuellen Werte für den Info-Abschnitt.
const Help = {
  node: null,
  lastFocus: null,

  build(info) {
    const H = HELP[currentLang()] || HELP.de;
    const modal = document.createElement("div");
    modal.id = "modal-help";
    modal.className = "modal hidden";
    modal.setAttribute("role", "dialog");
    modal.setAttribute("aria-modal", "true");
    modal.setAttribute("aria-label", H.title);
    const card = document.createElement("div");
    card.className = "card wide help";
    const head = document.createElement("div");
    head.className = "help-head";
    const h2 = document.createElement("h2");
    h2.textContent = H.title + " – StreamAnalyzer";
    const close = document.createElement("button");
    close.className = "tb";
    close.dataset.icon = "x";
    close.title = H.close + " (Esc)";
    close.setAttribute("aria-label", H.close);
    close.onclick = () => Help.close();
    head.append(h2, close);
    const body = document.createElement("div");
    body.className = "help-body";
    const nav = document.createElement("nav");
    nav.className = "help-nav";
    const content = document.createElement("div");
    content.className = "help-content";
    const all = [...H.sections.map(([id, title, html]) => ({ id, title, html })), { id: "info", title: H.info }];
    for (const s of all) {
      const a = document.createElement("a");
      a.href = "#help-" + s.id;
      a.textContent = s.title;
      a.onclick = ev => {
        ev.preventDefault();
        content.querySelector("#help-" + s.id).scrollIntoView({ block: "start", behavior: "smooth" });
      };
      nav.append(a);
      const sec = document.createElement("section");
      sec.id = "help-" + s.id;
      const h3 = document.createElement("h3");
      h3.textContent = s.title;
      sec.append(h3);
      if (s.html) {
        const div = document.createElement("div");
        div.innerHTML = s.html; // fester Text aus HELP, keine Fremddaten
        sec.append(div);
      } else {
        sec.append(Help.infoTable(H, info));
      }
      content.append(sec);
    }
    body.append(nav, content);
    card.append(head, body);
    modal.append(card);
    modal.addEventListener("click", ev => { if (ev.target === modal) Help.close(); });
    applyIcons(modal);
    document.body.append(modal);
    return modal;
  },

  infoTable(H, info) {
    const wrap = document.createElement("div");
    const tbl = document.createElement("table");
    const row = (k, v) => {
      const tr = document.createElement("tr");
      const a = document.createElement("td");
      const b = document.createElement("td");
      a.textContent = k;
      b.textContent = v;
      tr.append(a, b);
      tbl.append(tr);
    };
    row(H.version, info.version || "–");
    row(H.mode, info.mode === "controller" ? H.modeController : H.modeHelper);
    if (info.user) row(H.user, info.user);
    row(H.helper, info.helperOk ? H.connected + (info.helperVersion ? " · " + info.helperVersion : "") : H.notConnected);
    row(H.helperUrl, info.helperUrl || "–");
    row(H.webcodecs, typeof VideoDecoder === "function" ? H.yes : H.no);
    row(H.extension, document.documentElement.dataset.saExtension ? H.yes + " · " + document.documentElement.dataset.saExtension : H.notFound);
    row(H.browser, navigator.userAgent);
    const p = document.createElement("p");
    p.className = "muted";
    p.textContent = H.license;
    wrap.append(tbl, p);
    return wrap;
  },

  isOpen() { return !!(Help.node && !Help.node.classList.contains("hidden")); },

  open(info) {
    // bei jedem Öffnen neu aufbauen: Info-Werte und Sprache sind aktuell
    if (Help.node) Help.node.remove();
    Help.node = Help.build(info);
    Help.lastFocus = document.activeElement;
    Help.node.classList.remove("hidden");
    Help.node.querySelector(".help-head button").focus();
  },

  close() {
    if (!Help.node) return;
    Help.node.classList.add("hidden");
    if (Help.lastFocus && Help.lastFocus.focus) Help.lastFocus.focus();
  },
};
