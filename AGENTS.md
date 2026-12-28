# AGENTS.md – StreamAnalyzer

## Projekt
Multiview-Player (bis 6 Fenster) und Stream-Analyse für AV-over-IP/Broadcast in Rust + FFmpeg (GPL-3.0-or-later).
Schwesterprojekt von AV Pilot (https://github.com/Traxpoint/av-pilot); dessen Erkenntnisse gelten hier weiter.

## Grundregeln (Entscheidungen des Inhabers, 2026-12-20)
- **Mediendaten laufen nie über den Controller** (Align Controller). Quelle → PC des Nutzers direkt.
  Der Controller hat keinen Endpunkt, der eine Quelle öffnet, abruft oder weiterleitet – so bleibt es.
- **Dekodierung beim Nutzer**, GPU bevorzugt: Browser per WebCodecs (`prefer-hardware`, sonst `no-preference`);
  Ersatzweg im Helfer mit FFmpeg + Hardware (attach_hw: cuda, vaapi, …).
- Gestartet wird vom **Align Controller** aus (`serve`); der **Helfer** (`helper`) läuft auf dem Client.
- Pakete nur für **Debian und Ubuntu**, Erweiterung nur für **Firefox**; alle anderen Systeme nutzen **VLC** (2026-12-23).
- Jedes Fenster hat eigene Bedienelemente und eigene Lautstärke.
- Streams werden mit FFmpeg (und optional TSDuck) analysiert, Auffälligkeiten werden protokolliert.

- **Aktuelle Releases** für Rust, Crates, Actions, Basis-Images und Testwerkzeuge, sofern nichts dagegen spricht. **Ausnahme FFmpeg:**
  immer das Paket der Distribution (Image und Debian-Paket: Debian 13), nie selbst mitliefern, damit Sicherheitsupdates
  über apt ankommen (2026-12-26).

## Aufbau (src/)
- `main.rs` CLI: `helper`, `serve`, `healthcheck` (Docker-HEALTHCHECK, `health.rs`, nie per Shell), `native-host`, `native-install`, `probe`, `analyze`, `ts-check`.
- `native.rs` Native Messaging für die Browser-Erweiterung (stdout nur Protokoll!): `status`, `start` (Helfer
  losgelöst starten), `stop` (`/api/shutdown` + `helper.token`), `allow`/`remove`/`origins` (`helper.json`).
  `native-install` schreibt Startskript + Host-Manifest für Firefox und entfernt alte Chrome/Edge-Manifeste (≤ 0.2.3).
  `open-url streamanalyzer:start` startet den Helfer ohne Erweiterung (Menüdatei `…url-handler.desktop`). Jede Webseite
  kann die Adresse aufrufen: keine Parameter annehmen.
- `helper.rs` Helfer-Webserver (axum): nur 127.0.0.1, Host-Prüfung (DNS-Rebinding), Origin-Liste
  (`--allow-origin`, `SA_ALLOW_ORIGINS`, `helper.json` über `/pair`), `/ws` je Fenster (MAX_SESSIONS 6),
  `/api/hello` (für fremde Origins nur `allowed:false`), `/api/log*`. CORS + `Access-Control-Allow-Private-Network`.
- `media.rs` FFmpeg-Sitzung je Fenster (eigener Thread): `open()` mit protocol_whitelist + Interrupt (Stopp, 10 s ohne
  Daten), Weitergabe komprimierter Pakete (Annex B: Parametersätze vor Schlüsselbilder), Ersatz-Decoder `LocalVideo`
  (JPEG + 64×36-Luma für die Analyse) und Audio (PCM + Pegel), Echtzeit-Takt für Dateien, Neuverbindung mit Backoff
  bei Live-Quellen, Wächter-Thread für Aussetzer (`last` zählt nur echte Pakete, `io_last` für den Interrupt).
  Rückstau: `try_send`; Video verwirft bis zum nächsten Schlüsselbild.
- `detail.rs` Bittiefe, HDR-Art, Tonvariante; berichtigt Codecs, die FFmpeg in Transportströmen als MP3 rät (Stromtyp aus
  der PMT steht in `codec_tag`). `scan` liest dafür Pakete, nur bei `probe`: die Wiedergabe darf keine verlieren. Neue
  Formate mit StreamTest (https://github.com/Traxpoint/streamtest) prüfen, muss mit FFmpeg 6.1 bis 9.1 bauen.
- `proto.rs` WebSocket-Protokoll: JSON-Ereignisse (`ready`, `mode`, `tools`, `stats`, `alert`, `error`, `end`),
  Binär-Kopf 12 Byte `[Art][Flags][2×0][PTS µs i64 LE]`, Arten 1 Video, 2 Audio, 3 JPEG, 4 PCM.
  Steuerung vom Browser: `decode_video {max_width}`, `decode_audio`.
- `analysis.rs` Analyzer (Schwellwerte in `Limits`): corrupt/decode gesammelt je Sekunde in `tick()`, black/freeze/
  silence als Zustand mit Beginn/Ende (`Cond`), clipping gedrosselt, bitrate gegen gleitendes Mittel.
- `tsduck.rs` optional `tsp` als zweiter Empfänger (nur UDP/RTP mit `--reuse-port` und TS-Dateien), Plugins
  `continuity --json-line=CC:` und bei Live `pcrverify --input-synchronous --jitter-max`. Nie für SRT/RTSP/HLS
  (Punkt-zu-Punkt: zweiter Empfänger würde stören).
- `ts.rs` eigener TR-101-290-Prüfer (P1 + CRC/PCR-Wiederholung) für `ts-check`, mit Testströmen in den Tests.
- `alertlog.rs` Tagesdateien `analysis-JJJJ-MM-TT.jsonl` (30 Tage, max. 64 MB/Tag); Helfer und Controller.
- `controller.rs` Controller: Login-Pflicht (`auth.rs`, aus AV Pilot verschlankt), Quellen (Admins, `validate_source`,
  keine Dateipfade), Layout je Benutzer, `/api/events` (zentrales Protokoll, Metadaten vom Browser),
  `/downloads` (`DATA_DIR/downloads`, `/opt/stream-analyzer/downloads`), CSP `connect-src` nur Helfer.
  Origin-Prüfung bei schreibenden Anfragen (HTTP/2: Host aus `:authority`).
- `apphub.rs` Betrieb als App auf dem Align Controller und hinter Reverse-Proxys (wie `apphub.rs` in AV Pilot): Pfad-Präfix wird
  vor dem Routing abgeschnitten, `APP_ID` ⇒ Standard `TLS_MODE=off` (deshalb `TLS_MODE` nie im Dockerfile setzen),
  `align-app.json`. Die Oberfläche nutzt nur relative Adressen, neue `src`/`href`/`fetch` ebenso. `test/e2e-apphub.js` prüft es.
- `auth.rs` PBKDF2-HMAC-SHA256 600k, Sitzungen gehasht, Leerlauf 8 h / max. 7 Tage, Login-Bremse.
- `fsutil.rs` `atomic_write` (0600, fsync, rename, `.bak`), `load_json` (kaputte Datei → `*.defekt-<Zeit>`, nie still leer).
- `sandbox.rs` beschränkt den Dateizugriff mit Landlock (Helfer, Controller, `probe`/`analyze`), vor der tokio-Laufzeit und
  vererbt an Kinder (`tsp`). Neue Ordner, Geräte oder Hilfsprogramme dort freigeben; `test/e2e-sandbox.py` prüft es.
- `sync.rs` `lk()` statt `lock().unwrap()`.
- `tls.rs` eigenes Zertifikat oder selbstsigniert in `DATA_DIR/tls`.

## Frontend (static/, eingebettet per include_dir)
- Vanilla JS, keine Build-Kette; CSP ohne Inline-Skripte/-Stile (Stil nur per CSSOM).
- `player.js` Klasse `Player` (WebSocket, VideoDecoder/AudioDecoder, Ersatzweg, Audio-Ausgabe über gemeinsamen
  `AudioOut`-Kontext mit GainNode je Fenster, Pegel immer gemessen). VideoDecoder wird bei Fehlern neu angelegt;
  erst > 5 Fehler in 10 s → Ersatzweg.
- `app.js` Raster 1/2/4/6, Anmeldung, Helfer-Prüfung + Banner (Download, Zulassen), Quellen-Dialog, Protokoll
  (Filter, gespeichertes laden, CSV mit Formel-Schutz), Ereignisse an den Controller (alle 2 s, max. 200).
- `help.js` Hilfe (F1/?-Knopf) mit festen Texten de/en und Info-Abschnitt; Bedienänderungen dort nachziehen,
  ebenso `docs/ANLEITUNG.md` und `docs/SCHNELLANLEITUNG.md` (auch im .deb).
- `vlc.js` Wiedergabe mit VLC: übersetzt FFmpeg-Adressen nach VLC 3 (`convert`), erzeugt die `.xspf`. Auf Systemen ohne
  Helfer-Paket (`App.vlcMode`) öffnet ▶ VLC, und die Seite spricht den Helfer nicht an. Neue Adressformen brauchen einen
  Fall in `test/vlc.test.js` und, wenn möglich, einen echten Strom in `test/e2e-vlc.js`.
- `i18n.js` Deutsch + Englisch – neue Texte immer in beiden Sprachen. Symbole als eigene SVG (keine Emojis).

## Firefox-Erweiterung (extension/)
- MV3 für Firefox ≥ 140 (`background.scripts`, eingebaute Datenabfrage), Texte in `_locales/de|en`.
- Mozillas Richtlinien gelten (docs/ANLEITUNG.md 4.4): Seiten bekommen nur `ok`/`running`/Fehlercode (`forPage`), kein
  nachgeladener oder verkleinerter Code, nur nötige Berechtigungen, `https` außer auf localhost. Gehen neue Daten an
  den Helfer oder die Seite, `data_collection_permissions`, `dataHint`, Anleitung und `amo-metadata.json` anpassen.
- `background.js` Native Messaging + Controller-Liste; Brückenskript `content.js` nur für zugelassene Origins
  (dynamisch registriert, Host-Muster ohne Port, Origin wird je Nachricht geprüft), Seiten nur `status`/`start`.
- Test in echtem Firefox: `test/e2e-firefox.js` (geckodriver, ohne npm-Pakete), läuft in `tests.yml`.
- `app.js` erkennt die Erweiterung an `data-sa-extension` und startet den Helfer einmal selbst, bei `not_installed` bei jeder
  Prüfung erneut (startet so gleich nach der Installation). Ohne Erweiterung `startViaUrl`: von selbst nur, wenn der Helfer
  in diesem Browser schon erreichbar war (`sa_helper_seen`), je Tab einmal. `showHelperBanner` baut nur bei neuem Zustand neu auf.
- Pakete: `packaging/extension/build.sh` (firefox.zip).
- Firefox-Signatur: `packaging/extension/sign-firefox.sh` (web-ext, AMO „unlisted“) über
  `.github/workflows/firefox-signing.yml`; Secrets `AMO_API_KEY`, `AMO_API_SECRET`. AMO nimmt jede Version nur
  einmal an: Änderungen an `extension/` brauchen eine neue Version.

## Installationspakete
- `debian/`: Quellpaket `stream-analyzer` (3.0 native, debhelper 13, DEP-5). `debian/rules` baut mit
  `cargo --locked`, legt das Manifest per `stream-analyzer native-manifest` nach
  `/usr/lib/mozilla/…`. Version in `debian/changelog`
  mit Cargo.toml gleich halten. Gebaut für Debian 13 und Ubuntu 24.04 (eigene FFmpeg-Versionen, daher je ein Paket,
  `packaging/debian/build.sh`; auch das Dockerfile baut damit beide für die Downloads).
- `packaging/linux/`: Menüeintrag und AppStream-Daten (Autor, Lizenz für Discover/GNOME Software). Beim Öffnen einer
  `.deb`-Datei zeigt Discover immer „Unbekannter Autor“, „Unbekannt“ und „Voller Zugriff“ (fest einprogrammiert).
- `.github/workflows/container.yml` baut das Image bei jedem Release und dienstags das neueste Release erneut (frische
  Debian-Pakete, Stand des Tags, gleiche Versionsnummer). Alte Images in GHCR nicht löschen: Pakete können auf ihren Digest zeigen.
  Der Digest des aktuellen Images steht am Release in `stream-analyzer-<version>-image.txt`.
- `.github/workflows/packages.yml` baut und prüft beide Pakete (Installation, Native-Host-Aufruf) und hängt sie
  an das Release.

## Tests
- `cargo test` (Unit-Tests inkl. TS-Testströme, Analyzer, Auth, Origins, URL-Prüfung).
- `test/e2e-analyze.sh <binary>`: echte Datei mit CC-Fehlern durch `ts-check` und `analyze`.
- `test/e2e-sandbox.py <binary>`: Dateizugriff des laufenden Helfers und seiner Kinder, mit Gegenprobe ohne Schutz.
- `test/e2e-vlc.js [vlc]`: echte Ströme (UDP, RTP, SRT, RTSP, HLS) über die `.xspf` in VLC, zählt dekodierte Bilder. Linux in
  `tests.yml`, Windows und macOS in `vlc.yml`.
- Browser-Ende-zu-Ende lokal mit Puppeteer + Chrome (UDP-Multicast per ffmpeg, Controller + Helfer).
- CI: `.github/workflows/tests.yml` (fmt, clippy mit aktuellem Rust, Tests, E2E, Container-Probestart).

## Offene Punkte
- Autostart bei der Anmeldung, Tray.
- Aufnahme in den AppHub (Schritte bei NETGEAR) und Test auf einem echten Align Controller.
- Weitere Prüfungen: EBU-R128-Lautheit, SRT-Statistiken (Verlust, RTT), TR 101 290 P2/P3 vollständig.
