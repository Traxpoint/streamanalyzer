# StreamAnalyzer

**[Deutsch](README.md) | [English](README.en.md)**

**Multiview-Player und Stream-Analyse für AV-over-IP und Broadcast – Rust + FFmpeg, GPL-3.0.**

StreamAnalyzer zeigt bis zu **6 Ströme gleichzeitig im Browser** an, jeder mit eigenen Bedienelementen
und eigener Lautstärke, und **untersucht die Ströme laufend auf Fehler** (Aussetzer, beschädigte Pakete,
Continuity-Counter- und PCR-Fehler, Schwarzbild, Standbild, Stille, Übersteuerung). Auffälligkeiten
werden protokolliert – auf dem PC des Nutzers und zentral auf dem Controller.

Gestartet wird die Anwendung vom **NETGEAR Align Controller** aus (oder jedem anderen Server).
Die **Mediendaten laufen dabei nie über den Controller**: sie gehen direkt von der Quelle zum PC des
Nutzers und werden dort dekodiert – im Browser auf der **GPU** (WebCodecs), wenn vorhanden.

![Vier Fenster mit Analyse-Protokoll](docs/bilder/controller.png)

**Anleitungen:** [Schnellanleitung](docs/SCHNELLANLEITUNG.md) · [Ausführliche Anleitung](docs/ANLEITUNG.md) · In der App: **F1**

## Wie es funktioniert

```
 Quelle (SRT / RTP / UDP-Multicast / RTSP / HLS)
        │  Mediendaten – direkt
        ▼
 ┌──────────────────────── PC des Nutzers ─────────────────────────┐
 │  StreamAnalyzer-Helfer (127.0.0.1:8765)                          │
 │   • FFmpeg: Empfang + Demultiplexen, Analyse, Ersatz-Decoder     │
 │   • TSDuck (optional): Continuity, PCR-Jitter                    │
 │   • Protokoll ~/.config/stream-analyzer/logs/                    │
 │        │ WebSocket über Loopback (komprimierte Pakete)            │
 │        ▼                                                          │
 │  Browser: WebCodecs → GPU, 6 Fenster, Lautstärke je Fenster       │
 └───────────────────────────▲──────────────────────────────────────┘
                             │ nur Oberfläche, Anmeldung, Quellen,
                             │ Layouts, Ereignisse (keine Mediendaten)
                 NETGEAR Align Controller: stream-analyzer serve
```

* **Controller** (`stream-analyzer serve`, Docker-Image): Weboberfläche, Pflicht-Anmeldung, Quellenliste
  (Admins), Layout je Benutzer, zentrales Ereignisprotokoll, Download des Helfers. Es gibt bewusst keinen
  Endpunkt, der eine Quelle öffnet oder Daten weiterleitet.
* **Helfer** (`stream-analyzer helper`) auf dem PC des Nutzers: lauscht nur auf `127.0.0.1`, empfängt die
  Quelle direkt mit FFmpeg und reicht die **komprimierten** Pakete an den Browser weiter. Der Browser
  dekodiert per WebCodecs (GPU bevorzugt). Kann der Browser einen Codec nicht (z. B. MPEG-2, MP2, AC-3),
  dekodiert der Helfer lokal mit FFmpeg – wenn möglich mit Hardware-Beschleunigung (VAAPI, CUDA) – und schickt Bilder bzw. PCM.

Ohne Controller lässt sich der Helfer auch allein nutzen: `stream-analyzer helper --open`.

## Formate

| | Im Browser auf der GPU (WebCodecs) | Im Helfer mit FFmpeg |
|---|---|---|
| Video | H.264/AVC, H.265/HEVC, AV1, VP9, VP8 | MPEG-2, MPEG-4, JPEG 2000, ProRes, … (alles, was FFmpeg kann) |
| Audio | AAC (ADTS oder roh), Opus, MP3, FLAC | MP2, AC-3, E-AC-3, PCM, … |
| Transport | – | SRT, RTP, UDP/Multicast, RTSP, HLS (http/https), MPEG-TS-Dateien |

## Stream-Analyse

Läuft im Helfer für jedes Fenster mit (abschaltbar über die Startnachricht `analyze: false`):

| Prüfung | Werkzeug | Meldung |
|---|---|---|
| Keine Daten > 2 s | Helfer-Wächter | `stall` (Beginn/Ende) |
| Beschädigte Pakete (u. a. CC-Fehler) | FFmpeg-Demuxer | `corrupt` |
| Zeitstempelsprünge | FFmpeg | `discontinuity` |
| Dekodierfehler | FFmpeg-Decoder | `decode` |
| Schwarzbild ≥ 2 s, Standbild ≥ 3 s | FFmpeg (64×36-Luma) | `black`, `freeze` (Beginn/Ende) |
| Stille ≥ 5 s (< −60 dBFS), Übersteuerung | FFmpeg-Audio | `silence`, `clipping` |
| Bitrate unter 50 % des Mittels | Helfer | `bitrate` |
| Auflösungswechsel | FFmpeg | `resolution` |
| Continuity Counter, PCR-Jitter (UDP/RTP-Multicast) | **TSDuck** `tsp` (optional) | `tsduck_cc`, `tsduck_pcr` |
| Verbindung verloren, neuer Versuch | Helfer | `reconnect` |

Zusätzlich auf der Kommandozeile:

```bash
stream-analyzer probe udp://@239.1.1.1:5000            # Ströme und Codecs (JSON)
stream-analyzer analyze srt://10.0.0.5:9000 --seconds 30 # Analyse mit Ereignissen (JSON)
stream-analyzer ts-check udp://@239.1.1.1:5000 --seconds 10  # TR 101 290 Priorität 1/2 (eigener Prüfer)
stream-analyzer ts-check aufnahme.ts
```

**Protokoll:** jedes Ereignis als JSON-Zeile – im Helfer unter `~/.config/stream-analyzer/logs/analysis-JJJJ-MM-TT.jsonl`
(30 Tage), auf dem Controller unter `<DATA_DIR>/events/` (mit Benutzer). In der Oberfläche: **Protokoll** →
filtern, gespeichertes laden, als CSV exportieren.

## Schnellstart

### Controller (Docker, z. B. Align Controller)

Jedes Release baut das Image (Workflow `container.yml`) und legt es unter `ghcr.io/traxpoint/stream-analyzer` ab;
selbst bauen: siehe [Image selbst bauen](#image-selbst-bauen). Ohne Registry: `./build-app.sh` erzeugt
`dist/stream-analyzer-<version>.app` (gzip-komprimiertes `docker save`, wie bei AV Pilot) – auf dem Docker-Host
`docker load -i stream-analyzer-<version>.app`. `./build-app.sh --prebuilt` nimmt das schon gebaute
Release-Programm samt FFmpeg-Bibliotheken (Build-System Ubuntu 24.04) und braucht im Docker-Build keine Paketquellen
(nur zum Testen: ohne die FFmpeg-Sicherheitsupdates von Debian).
`app.json` beschreibt Port, Volume und Umgebungsvariablen.

```bash
docker run -d --restart unless-stopped --name stream-analyzer \
  -p 8443:8443 -v sa-data:/data \
  ghcr.io/traxpoint/stream-analyzer:latest
```

Jede Woche baut derselbe Workflow das neueste Release noch einmal mit den aktuellen Sicherheitsupdates von Debian (vor
allem FFmpeg), unter derselben Versionsnummer. Ein laufender Container bekommt sie erst nach `docker pull` und
Neuanlegen, siehe [Anleitung 2.1](docs/ANLEITUNG.md#21-docker-host). Die `.app` am Release bleibt auf dem Stand des
Veröffentlichungstags.

`https://<controller>:8443` öffnen, mit **`admin` / `password`** anmelden und ein eigenes Passwort setzen.
Unter **Quellen** (Admins) die Adressen anlegen.

> Wie bei AV Pilot gilt: Auf dem NETGEAR Align Controller lassen sich Apps nur über den **NETGEAR Align AppHub**
> installieren. StreamAnalyzer ist dafür vorbereitet, dort aber noch nicht verfügbar. Das Image hier ist für Docker-Hosts.

#### Image selbst bauen

Nötig sind nur Docker (mit BuildKit), Git, ein amd64-Rechner und Internetzugang:

```bash
git clone https://github.com/Traxpoint/streamanalyzer
cd streamanalyzer
git checkout v0.3.6                      # gewünschtes Release; ohne diese Zeile: aktueller Stand
docker build --pull --no-cache-filter runtime -t stream-analyzer:0.3.6 .
docker run -d --restart unless-stopped --name stream-analyzer -p 8443:8443 -v sa-data:/data stream-analyzer:0.3.6
```

Rust, FFmpeg-Bibliotheken und beide Helfer-Pakete (`.deb`) holt und baut das `Dockerfile` selbst. FFmpeg im Image ist
das Paket aus Debian 13. Derselbe Befehl holt bei jedem Neubau die aktuellen Sicherheitsupdates. Paketstände und
Compiler sind nicht festgeschrieben, das Ergebnis ist deshalb nicht bitgleich mit dem veröffentlichten Image.

### Wiedergabe auf dem PC des Nutzers

| System | Wiedergabe |
|---|---|
| Debian 13, Ubuntu 24.04 (amd64) | Helfer: `sudo apt install ./stream-analyzer_<version>+deb13_amd64.deb` bzw. `+ubuntu24.04`; dazu Firefox mit Erweiterung |
| Windows, macOS, andere Linux-Distributionen | [VLC](https://www.videolan.org/vlc/) installieren; ▶ auf der Controller-Seite öffnet die Quelle in VLC (ohne Analyse und Raster) |

Die `.deb` gibt es in der Oberfläche des Controllers und im Release. Mit VLC laufen UDP/Multicast, RTP, SRT, HLS und
RTSP; Einschränkungen stehen in der [Anleitung, Abschnitt 13](docs/ANLEITUNG.md#13-wiedergabe-mit-vlc-windows-macos-andere).
Der Knopf **VLC** in jedem Fenster ist auch unter Debian und Ubuntu da. Die Mediendaten laufen auch hier nie über den Controller.

Läuft der Helfer nicht, startet ihn die Controller-Seite: mit der Firefox-Erweiterung von selbst, sonst über **Helfer
starten** (der Browser fragt einmal nach). Ist er nicht installiert, zeigt sie Paket und Befehl. Von Hand geht es auch:

```bash
stream-analyzer helper --allow-origin https://<controller>:8443
```

Ohne `--allow-origin` zeigt die Oberfläche **„Controller im Helfer zulassen“**: ein Klick öffnet eine
Bestätigungsseite des Helfers, nach dem Zulassen ist der Controller dauerhaft eingetragen
(`~/.config/stream-analyzer/helper.json`).

Optional **TSDuck** installieren (https://tsduck.io) für die zusätzliche MPEG-TS-Prüfung.

### Firefox-Erweiterung

Die Erweiterung ist die bequeme Bedienung für den Helfer: Sie startet und beendet ihn über **Native Messaging**
und lässt Controller zu. Die Controller-Seite startet den Helfer dann selbst, sobald er gebraucht wird.
Die Erweiterung empfängt keine Ströme – das macht weiterhin der Helfer, direkt von der Quelle. Browser dürfen
Erweiterungen weder UDP/SRT/RTSP empfangen noch FFmpeg ausführen lassen; deshalb bleibt der Helfer nötig.

1. Helfer-Paket installieren (richtet den Host `de.traxpoint.streamanalyzer` für Firefox ein).
2. Erweiterung installieren: signierte `…-firefox.xpi` aus dem GitHub-Release in Firefox ziehen (Signierung:
   Anleitung 4.1); zum Ausprobieren die `…-firefox.zip` über `about:debugging` → „Temporäres Add-on laden“. ID `streamanalyzer@traxpoint.de`.
3. Im Symbol der Erweiterung die Adresse des Controllers zulassen und den Zugriff auf die Seite erlauben.

Schutz: Nur zugelassene Controller-Seiten (Origin inkl. Port) erhalten das Brückenskript und dürfen nur
„Status“ und „Starten“ auslösen; Zulassen, Entfernen und Beenden gehen nur aus dem Popup. Das Beenden des
Helfers verlangt einen Schlüssel aus `helper.token` (nur für den Benutzer lesbar) und ist aus dem Browser
heraus gesperrt.

**Browser:** aktueller Firefox (WebCodecs). Chrome und Edge gehen ohne Erweiterung; Chrome fragt ggf. einmal nach der Erlaubnis
für den „Zugriff auf lokale Netzwerkgeräte“ – das ist die Verbindung zum Helfer auf `127.0.0.1`.

## Einstellungen

| Variable | Rolle | Standard | Bedeutung |
|---|---|---|---|
| `LISTEN` | Controller | `0.0.0.0:8443` | Adresse/Port |
| `DATA_DIR` | Controller | `./data` (Image: `/data`) | Benutzer, Quellen, Layouts, Ereignisse, TLS |
| `TLS_MODE` | Controller | `https` | `off` nur hinter einem TLS-Proxy (Standard als App auf dem Align Controller) |
| `BASE_PATH` | Controller | | Unterpfad hinter einem Reverse-Proxy, z. B. `/stream-analyzer` |
| `TLS_CERT`, `TLS_KEY` | Controller | – | eigenes Zertifikat (PEM), sonst selbstsigniert |
| `HELPER_URL` | Controller | `http://127.0.0.1:8765` | Adresse des Helfers aus Sicht des Browsers |
| `SA_LISTEN` | Helfer | `127.0.0.1:8765` | nur ändern, wenn nötig |
| `SA_ALLOW_ORIGINS` | Helfer | – | zugelassene Controller, kommagetrennt |
| `SA_CONFIG_DIR` | Helfer | `~/.config/stream-analyzer` | Konfiguration + Protokoll |
| `SA_HWACCEL` | Helfer | an | `off` = lokale Dekodierung nur in Software |
| `SA_TSDUCK`, `SA_TSP` | Helfer | an, `tsp` | `off` schaltet TSDuck ab; Pfad zu `tsp` |
| `SA_PCR_JITTER_US` | Helfer | `5000` | Meldeschwelle PCR-Jitter in µs |
| `SA_FFMPEG_LOG` | beide | – | `error`/`info`/`debug` für FFmpeg-Meldungen |

## Sicherheit

* Controller: Login-Pflicht, PBKDF2-HMAC-SHA256 (600 000 Runden), erzwungener Passwortwechsel, Login-Bremse,
  Sitzungen nur gehasht, Cookies `HttpOnly`/`SameSite=Strict`/`Secure`, Origin-Prüfung bei schreibenden
  Anfragen, strenge CSP (die Seite darf nur mit dem Helfer auf `127.0.0.1` sprechen), HTTPS als Standard.
* Erweiterung: Native-Host nur für die eigene Erweiterungs-ID, Seiten dürfen nur Status/Start, `/api/shutdown`
  nur ohne Origin und mit Schlüssel.
* Helfer: nur Loopback, Host-Header-Prüfung (DNS-Rebinding), Origin-Liste, Bestätigungsseite nicht einbettbar,
  Protokoll-Whitelist für FFmpeg (kein `concat:`, `pipe:` …), höchstens 6 Wiedergaben.
* Siehe [SECURITY.md](SECURITY.md).

## Entwicklung

```bash
sudo apt install pkg-config clang libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev
cargo test && cargo clippy --all-targets -- -D warnings
cargo run -- helper --open
```

Aufbau und Regeln für Mitwirkende: [AGENTS.md](AGENTS.md). Änderungen: [CHANGELOG.md](CHANGELOG.md).

## Lizenz und Komponenten

StreamAnalyzer steht unter der **GNU General Public License v3.0 oder später** ([LICENSE](LICENSE)).

| Komponente | Lizenz | Verwendung |
|---|---|---|
| [FFmpeg](https://ffmpeg.org) | LGPL-2.1+/GPL-2+ (je nach Build) | dynamisch gelinkt über [ffmpeg-next](https://github.com/zmwangx/rust-ffmpeg) (WTFPL) |
| [TSDuck](https://tsduck.io) | BSD-2-Clause | optional, eigener Prozess (`tsp`) |
| axum, tokio, serde, rustls, rcgen, … | MIT/Apache-2.0 | siehe `Cargo.lock` |

## Hilfe und Kontakt

Fragen, Fehler und Wünsche: <https://github.com/Traxpoint/streamanalyzer>
