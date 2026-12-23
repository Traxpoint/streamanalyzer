# StreamAnalyzer – Ausführliche Anleitung

Diese Anleitung beschreibt die Einrichtung von Controller, Helfer und Browser-Erweiterung unter **Linux**,
**macOS** und **Windows** mit **Chrome**, **Edge** und **Firefox**. Die Kurzfassung steht in der
[Schnellanleitung](SCHNELLANLEITUNG.md).

Stand: Version 0.2.3.

## Inhalt

1. [Überblick](#1-überblick)
2. [Controller einrichten](#2-controller-einrichten)
3. [Helfer einrichten](#3-helfer-einrichten)
4. [Browser-Erweiterung](#4-browser-erweiterung)
5. [Browser vorbereiten](#5-browser-vorbereiten)
6. [GPU und Treiber](#6-gpu-und-treiber)
7. [Netzwerk und Firewall](#7-netzwerk-und-firewall)
8. [TSDuck (optional)](#8-tsduck-optional)
9. [Ohne Erweiterung: Helfer von Hand oder automatisch starten](#9-ohne-erweiterung-helfer-von-hand-oder-automatisch-starten)
10. [Prüfen, ob alles läuft](#10-prüfen-ob-alles-läuft)
11. [Fehlersuche](#11-fehlersuche)
12. [Dateien, Protokolle, Deinstallation](#12-dateien-protokolle-deinstallation)

---

## 1. Überblick

```
Quelle (SRT/RTP/UDP/RTSP/HLS) ──────────────► Helfer auf dem PC ──127.0.0.1──► Browser (Dekodierung auf der GPU)
                                                     ▲                               │
                                       Native Messaging (Start/Stopp)                │ Oberfläche, Anmeldung,
                                                     │                               │ Quellen, Layouts
                                              Browser-Erweiterung                    ▼
                                                                            Controller (Docker / Align Controller)
```

| Teil | Wo | Aufgabe |
|---|---|---|
| **Controller** | Docker-Host bzw. Align Controller | Oberfläche, Anmeldung, Quellenliste, Layouts, zentrales Protokoll, Downloads. Fasst **nie** Mediendaten an. |
| **Helfer** | PC des Nutzers | Empfängt die Ströme direkt mit FFmpeg, analysiert sie, gibt sie über `127.0.0.1:8765` an den Browser. |
| **Browser** | PC des Nutzers | Dekodiert per WebCodecs auf der GPU, zeigt bis zu 6 Fenster. |
| **Erweiterung** | im Browser | Startet/beendet den Helfer über Native Messaging, verwaltet zugelassene Controller. Empfängt keine Medien. |

Warum es den Helfer braucht: Browser (auch Erweiterungen) können weder UDP/Multicast, SRT oder RTSP empfangen
noch FFmpeg ausführen.

### Unterstützte Systeme

| | Linux | macOS | Windows |
|---|---|---|---|
| Helfer | `.deb` für Debian 13 und Ubuntu/TUXEDO OS 24.04 (amd64); Archiv für andere Distributionen (glibc ≥ 2.39) | `.pkg` für die aktuelle macOS-Version (Apple Silicon) | `.msi` für Windows 10 und 11 (x64) |
| Chrome | ✔ | ✔ | ✔ |
| Edge | ✔ | ✔ | ✔ |
| Firefox | ✔ ab 130 | ✔ ab 130 | ✔ ab 130 |
| Hardware-Dekodierung im Helfer | VA-API, CUDA | VideoToolbox | D3D11VA, DXVA2, CUDA |

> Die Pakete richten Native Messaging systemweit ein (Windows/macOS: Chrome, Edge, Firefox; Debian/Ubuntu: Chromium,
> Firefox). Unter Linux für Google Chrome und Microsoft Edge einmal `stream-analyzer native-install` ausführen.
> Windows- und macOS-Pakete sind nicht signiert (siehe 3.2 und 3.3).

---

## 2. Controller einrichten

### 2.1 Docker-Host

```bash
# Variante A: aus der .app-Datei (Release-Anhang)
docker load -i stream-analyzer-0.2.3.app
# Variante B: aus der GitHub-Container-Registry (bei privatem Repository vorher: docker login ghcr.io)
docker pull ghcr.io/traxpoint/stream-analyzer:0.2.3 && docker tag ghcr.io/traxpoint/stream-analyzer:0.2.3 stream-analyzer:0.2.3

docker run -d --restart unless-stopped --name stream-analyzer \
  -p 8443:8443 -v sa-data:/data stream-analyzer:0.2.3
```

* Aufruf: `https://<adresse>:8443`. Das Zertifikat ist selbstsigniert; die Warnung einmal bestätigen oder ein
  eigenes Zertifikat einbinden (`-e TLS_CERT=/data/cert.pem -e TLS_KEY=/data/key.pem`).
* Erste Anmeldung: **admin / password**, danach wird ein neues Passwort verlangt.
* **Quellen** (nur Admins): Name, Gruppe, Adresse, z. B. `udp://@239.10.10.10:5000`, `srt://kamera:9000`,
  `rtsp://encoder/stream`.
* **Aktualisieren:** neues Image laden, Container mit `docker rm -f stream-analyzer` entfernen und mit demselben
  `docker run`-Befehl neu anlegen. Das Volume `sa-data` (Benutzer, Quellen, Layouts) bleibt erhalten.

### 2.2 NETGEAR Align Controller

Der Align Controller installiert nur Pakete aus dem **NETGEAR Align AppHub**. Die `.app` aus dem Release ist ein
Docker-Image für Docker-Hosts; für den Align Controller ist `app.json` als Vorlage für das AppHub-Paket
vorbereitet (siehe `HINWEIS-ALIGN-CONTROLLER.txt`).

---

## 3. Helfer einrichten

Die Installationspakete stehen im GitHub-Release (`Traxpoint/streamanalyzer` → *Releases*).

### 3.1 Debian und Ubuntu (.deb)

| System | Paket |
|---|---|
| Debian 13 „trixie“ | `stream-analyzer_0.2.3+deb13_amd64.deb` |
| Ubuntu 24.04, TUXEDO OS 24.04, Linux Mint 22 | `stream-analyzer_0.2.3+ubuntu24.04_amd64.deb` |

```bash
sudo apt install ./stream-analyzer_0.2.3+ubuntu24.04_amd64.deb
stream-analyzer native-install      # einmal je Benutzer, für Google Chrome / Edge / Brave / Vivaldi
```

Das Paket folgt den Debian-Regeln: FFmpeg kommt aus den Paketquellen der Distribution, das Programm liegt in
`/usr/bin/stream-analyzer`, die Handbuchseite unter `man stream-analyzer`, die Anleitungen unter
`/usr/share/doc/stream-analyzer/`. Native Messaging ist systemweit für **Chromium** und **Firefox** eingerichtet;
die Browser-Erweiterung liegt entpackt in `/usr/share/stream-analyzer/extension`.
Entfernen: `sudo apt remove stream-analyzer`.

**Andere Distributionen** (Fedora 40+, Arch …): Archiv aus den Downloads der Controller-Oberfläche nehmen –
`stream-analyzer-helper-0.2.3-linux-x86_64.tar.gz` (bringt FFmpeg mit, braucht glibc ≥ 2.39):

```bash
mkdir -p ~/Programme && cd ~/Programme
tar xzf ~/Downloads/stream-analyzer-helper-0.2.3-linux-x86_64.tar.gz
cd stream-analyzer-helper-0.2.3-linux-x86_64
./install-browser.sh
```

**Firefox als Flatpak** wird nicht unterstützt (Native Messaging ist dort gesperrt) – Firefox aus dem Paket
oder als Snap nehmen.

### 3.2 Windows 10 und 11 (.msi)

1. `stream-analyzer-0.2.3-windows-x64.msi` doppelklicken. Weil das Paket (noch) nicht signiert ist, zeigt
   SmartScreen „Der Computer wurde durch Windows geschützt“ → **Weitere Informationen** → **Trotzdem ausführen**.
   Ist unter Windows 11 die *intelligente App-Steuerung* (Smart App Control) aktiv, kann sie unsignierte Programme
   ganz blockieren; eine Ausnahme für einzelne Programme gibt es nicht.
2. Installiert wird nach `C:\Program Files\StreamAnalyzer` (Programm, FFmpeg, Erweiterung, Anleitungen). Native
   Messaging wird systemweit für **Chrome, Edge und Firefox** eingetragen – kein weiterer Schritt nötig.
3. Startmenü → *StreamAnalyzer*: **Helfer** (startet den Helfer von Hand), **Anleitung**,
   **Browser-Erweiterung (Ordner)**.
4. Unbeaufsichtigt (Softwareverteilung): `msiexec /i stream-analyzer-0.2.3-windows-x64.msi /qn`.
   Entfernen über *Einstellungen → Apps* oder `msiexec /x … /qn`.

### 3.3 macOS (.pkg)

1. `stream-analyzer-0.2.3-macos-arm64.pkg` öffnen. Das Paket ist für die aktuelle macOS-Version und Apple Silicon
   gebaut. Weil es (noch) nicht von Apple beglaubigt ist, blockiert Gatekeeper den ersten Versuch: *Systemeinstellungen
   → Datenschutz & Sicherheit* → **Dennoch öffnen**.
2. Installiert werden `/usr/local/bin/stream-analyzer` (mit gebündeltem FFmpeg) und Native Messaging systemweit für
   **Chrome, Edge, Chromium und Firefox**. Erweiterung und Anleitungen liegen in
   `/Library/Application Support/StreamAnalyzer/`.
3. Entfernen: `sudo "/Library/Application Support/StreamAnalyzer/uninstall.sh"`.

### 3.4 Aus dem Quelltext bauen (alle Systeme)

Für Entwickler oder andere Architekturen. Linux: siehe README (*Entwicklung*), danach
`stream-analyzer native-install`.

#### macOS

1. Werkzeuge installieren ([Homebrew](https://brew.sh)):
   ```bash
   brew install ffmpeg pkg-config rustup
   rustup-init -y && source ~/.cargo/env
   xcode-select --install   # falls noch nicht vorhanden
   ```
2. Bauen:
   ```bash
   git clone https://github.com/Traxpoint/streamanalyzer.git && cd streamanalyzer
   git checkout v0.2.3
   cargo build --release
   mkdir -p ~/Applications/StreamAnalyzer
   cp target/release/stream-analyzer ~/Applications/StreamAnalyzer/
   ```
3. Für die Browser einrichten:
   ```bash
   ~/Applications/StreamAnalyzer/stream-analyzer native-install
   ```
   Die Manifeste landen in `~/Library/Application Support/<Browser>/NativeMessagingHosts/`.
4. Browser neu starten.

Die FFmpeg-Bibliotheken kommen von Homebrew; nach einem `brew upgrade ffmpeg` mit neuer Hauptversion den Helfer
neu bauen.

#### Windows

1. Werkzeuge installieren (PowerShell):
   ```powershell
   winget install Rustlang.Rustup Microsoft.VisualStudio.2022.BuildTools LLVM.LLVM Git.Git
   ```
   In den Build Tools die Arbeitslast **„Desktopentwicklung mit C++“** auswählen.
2. FFmpeg als **shared**-Build mit Entwicklerdateien besorgen, z. B. von
   [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds/releases) die Datei
   `ffmpeg-n7.1-latest-win64-gpl-shared-7.1.zip`, nach `C:\ffmpeg` entpacken (darin `bin`, `include`, `lib`).
3. Bauen:
   ```powershell
   $env:FFMPEG_DIR = "C:\ffmpeg"
   $env:LIBCLANG_PATH = "C:\Program Files\LLVM\bin"
   git clone https://github.com/Traxpoint/streamanalyzer.git; cd streamanalyzer
   git checkout v0.2.3
   cargo build --release
   New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\StreamAnalyzer" | Out-Null
   Copy-Item target\release\stream-analyzer.exe, C:\ffmpeg\bin\*.dll "$env:LOCALAPPDATA\StreamAnalyzer\"
   ```
4. Für die Browser einrichten:
   ```powershell
   & "$env:LOCALAPPDATA\StreamAnalyzer\stream-analyzer.exe" native-install
   ```
   Das legt `native-host.bat` und die Manifeste in `%APPDATA%\stream-analyzer` ab und trägt sie in der
   Registry ein (`HKCU\Software\Google\Chrome\…`, `…\Microsoft\Edge\…`, `…\Mozilla\…\NativeMessagingHosts`).
5. Browser neu starten.

---

## 4. Browser-Erweiterung

Die ZIP-Dateien stehen in den **Downloads** der Controller-Oberfläche und im GitHub-Release:

* `stream-analyzer-extension-0.2.3-chromium.zip` – Chrome und Edge (feste ID `ndjmmecabalcinkdkamjpjgdkdmhjmaf`)
* `stream-analyzer-extension-0.2.3-firefox.zip` – Firefox, unsigniert (ID `streamanalyzer@traxpoint.de`)
* `stream-analyzer-extension-<version>-firefox.xpi` – Firefox, von Mozilla signiert (nur im GitHub-Release)

### 4.1 Chrome (alle Systeme)

1. ZIP in einen **festen** Ordner entpacken (Linux z. B. `~/Programme/stream-analyzer-extension`,
   macOS `~/Applications/StreamAnalyzer/extension`, Windows `%LOCALAPPDATA%\StreamAnalyzer\extension`).
   Wird der Ordner gelöscht, verschwindet die Erweiterung.
2. `chrome://extensions` öffnen → rechts oben **Entwicklermodus** einschalten.
3. **Entpackte Erweiterung laden** → den Ordner wählen.
4. Über das Puzzle-Symbol die Erweiterung **anheften**.

### 4.2 Edge (alle Systeme)

Wie Chrome, Adresse `edge://extensions`, Schalter **Entwicklermodus** links unten.
Unter Windows weist Edge beim Start gelegentlich auf Erweiterungen im Entwicklermodus hin – **Beibehalten** wählen.

### 4.3 Firefox (alle Systeme)

Firefox installiert dauerhaft nur Erweiterungen, die **von Mozilla signiert** sind.

* **Dauerhaft:** `stream-analyzer-extension-<version>-firefox.xpi` aus dem GitHub-Release laden und per Drag & Drop
  in Firefox ziehen → **Hinzufügen**. Fehlt die `.xpi` im Release, wurde es noch nicht signiert (siehe unten).
* **Zum Ausprobieren:** `about:debugging#/runtime/this-firefox` → **Temporäres Add-on laden…** →
  die ZIP wählen. Gilt bis zum Neustart von Firefox.
* Firefox ESR, Developer Edition und Nightly können unsignierte Erweiterungen laden
  (`about:config` → `xpinstall.signatures.required` = `false`).

**Signieren (für den Herausgeber).** Die Erweiterung wird „nicht gelistet“ eingereicht: Mozilla signiert sie, sie
erscheint aber nicht im Add-on-Verzeichnis.

1. Einmalig: bei [addons.mozilla.org](https://addons.mozilla.org/developers/addon/api/key/) anmelden und
   API-Zugangsdaten erzeugen. Im GitHub-Repository unter *Settings → Secrets and variables → Actions* als
   `AMO_API_KEY` (JWT-Aussteller) und `AMO_API_SECRET` (JWT-Geheimnis) speichern.
2. Danach signiert der Workflow *Firefox-Erweiterung signieren* jedes neue Release und hängt die `.xpi` an. Für ein
   vorhandenes Release: *Actions → Firefox-Erweiterung signieren → Run workflow* und das Tag angeben.
3. Prüft Mozilla die Version von Hand, endet der Lauf mit einem Hinweis. Später erneut starten; die Version wird
   dann nicht noch einmal eingereicht, sondern nur abgeholt.

Ohne GitHub: `WEB_EXT_API_KEY=… WEB_EXT_API_SECRET=… packaging/extension/sign-firefox.sh dist`, oder die
`…-firefox.zip` im [Entwicklerbereich](https://addons.mozilla.org/developers/) von Hand als „nicht gelistet“ hochladen.

### 4.4 Verteilung im Unternehmen

* **Chrome/Edge:** Richtlinie `ExtensionInstallForcelist` mit einer selbst gehosteten `.crx` samt Update-XML
  oder über den Chrome Web Store bzw. die Edge-Add-ons. Bekommt die Erweiterung dort eine andere ID, diese beim
  Helfer zulassen: `stream-analyzer native-install --chrome-id <id>`.
* **Firefox:** signierte `.xpi` per Richtlinie `ExtensionSettings` (`installation_mode: force_installed`).

### 4.5 Controller zulassen

1. Auf das Symbol der Erweiterung klicken. Oben steht der Zustand des Helfers (**läuft**, **gestoppt** oder
   **nicht eingerichtet**).
2. Unter **Zugelassene Controller** die Adresse mit Port eintragen (ist der Controller im aktuellen Tab
   geöffnet, ist sie schon vorausgefüllt), z. B. `https://192.168.50.10:8443` → **Zulassen**.
3. Die Frage nach dem Zugriff auf die Seite **erlauben**. Nur damit kann die Controller-Seite den Helfer selbst
   starten. (Firefox schließt dabei manchmal das Popup – die Zulassung ist trotzdem gespeichert.)

Danach: Controller-Seite neu laden → der Helfer startet von selbst, oben rechts steht **„Helfer verbunden“**.
Im Popup lässt sich der Helfer jederzeit **starten** und **beenden**.

Was die Controller-Seite darf: nur den Zustand abfragen und den Helfer starten. Zulassen, Entfernen und Beenden
gehen nur über das Popup.

---

## 5. Browser vorbereiten

| Einstellung | Chrome | Edge | Firefox |
|---|---|---|---|
| Grafikbeschleunigung | *Einstellungen → System → „Grafikbeschleunigung verwenden, wenn verfügbar“* | *Einstellungen → System und Leistung → „Grafikbeschleunigung verwenden, wenn verfügbar“* | *Einstellungen → Allgemein → Leistung → „Hardwarebeschleunigung verwenden, wenn verfügbar“* |
| Prüfen | `chrome://gpu` → „Video Decode: Hardware accelerated“ | `edge://gpu` | `about:support` → „Media“ / „HARDWARE_VIDEO_DECODING“ |
| Zugriff auf lokale Netzwerkgeräte | beim ersten Öffnen **Zulassen** | beim ersten Öffnen **Zulassen** | – |
| Ton | Autoplay erlaubt nach dem ersten Klick | wie Chrome | Wiedergabe-Symbol in der Adresszeile → Ton zulassen |

**Linux + Chrome/Edge:** Die Hardware-Dekodierung ist dort oft standardmäßig aus. In `chrome://flags` den
Eintrag **„Hardware-accelerated video decode“** auf *Enabled* stellen, neu starten und in `chrome://gpu`
prüfen. Mit NVIDIA zusätzlich `nvidia-vaapi-driver` installieren.

**Linux + Firefox:** VA-API ist bei Intel und AMD ab Firefox 115 eingeschaltet, sobald der Treiber da ist
(siehe 6.1).

---

## 6. GPU und Treiber

Die Hardware wird an zwei Stellen genutzt:

* **Im Browser (WebCodecs):** H.264, HEVC (je nach Browser/System), VP9, AV1, AAC, Opus. Das ist der
  Normalfall.
* **Im Helfer (FFmpeg):** für alles, was der Browser nicht kann (z. B. MPEG-2, AC-3, ProRes, JPEG 2000). Der
  Helfer probiert der Reihe nach CUDA, VA-API, D3D11VA, DXVA2, VideoToolbox und fällt sonst auf Software zurück.

### 6.1 Linux

| GPU | Pakete (Ubuntu/Debian) | Prüfen |
|---|---|---|
| Intel (ab Broadwell) | `sudo apt install intel-media-va-driver-non-free vainfo` | `vainfo` listet H.264/HEVC mit `VAEntrypointVLD` |
| Intel (ältere) | `sudo apt install i965-va-driver vainfo` | wie oben |
| AMD | `sudo apt install mesa-va-drivers vainfo` | wie oben |
| NVIDIA | proprietärer Treiber (`sudo ubuntu-drivers install`), für den Browser zusätzlich `nvidia-vaapi-driver` | `nvidia-smi`; der Helfer nutzt CUDA |

Bei Laptops mit zwei GPUs entscheidet der Browser selbst; `chrome://gpu` zeigt, welche benutzt wird.

### 6.2 macOS

Nichts zu installieren: Browser und Helfer nutzen VideoToolbox.

### 6.3 Windows

Aktuellen Grafiktreiber vom Hersteller (Intel, AMD, NVIDIA) installieren. Für HEVC im Browser ggf. die
„HEVC-Videoerweiterungen“ aus dem Microsoft Store. Der Helfer nutzt D3D11VA bzw. CUDA.

---

## 7. Netzwerk und Firewall

Der Helfer lauscht nur auf `127.0.0.1:8765` – dafür ist keine Freigabe nötig. Freigegeben werden müssen die
**eingehenden Ströme**:

| Quelle | Was nötig ist |
|---|---|
| UDP/RTP-Multicast | PC im richtigen VLAN, IGMP-Snooping/Querier im Netz, UDP-Port der Quelle in der Firewall offen |
| SRT als Listener (`srt://:9000?mode=listener`) | UDP-Port eingehend offen |
| SRT als Caller, RTSP, HLS | ausgehend, meist nichts zu tun |

* **Linux (ufw):** `sudo ufw allow 5000/udp` (je Port). Zusätzlich den Empfangspuffer vergrößern – der Helfer
  fordert 8 MB an, Linux erlaubt ohne Anpassung nur ca. 200 KB; bei hohen Bitraten gehen sonst Pakete verloren:
  ```bash
  echo 'net.core.rmem_max=26214400' | sudo tee /etc/sysctl.d/90-streamanalyzer.conf
  sudo sysctl --system
  ```
* **macOS:** Beim ersten Empfang fragt die Firewall, ob `stream-analyzer` eingehende Verbindungen annehmen darf
  → **Erlauben**.
* **Windows:** Beim ersten Empfang fragt die Windows-Firewall → für **private Netzwerke** zulassen. Oder:
  ```powershell
  New-NetFirewallRule -DisplayName "StreamAnalyzer" -Direction Inbound -Protocol UDP `
    -Program "$env:LOCALAPPDATA\StreamAnalyzer\stream-analyzer.exe" -Action Allow -Profile Private,Domain
  ```

---

## 8. TSDuck (optional)

Mit [TSDuck](https://tsduck.io) prüft der Helfer MPEG-TS über UDP/RTP zusätzlich auf Continuity-Fehler und
PCR-Jitter (ETR 290). Ohne TSDuck laufen alle übrigen Prüfungen trotzdem.

| System | Installation |
|---|---|
| Linux | `.deb`/`.rpm` von den [TSDuck-Releases](https://github.com/tsduck/tsduck/releases) (Ubuntu 24.04: `tsduck_*.ubuntu24_amd64.deb`, `sudo apt install ./tsduck_*.deb`) |
| macOS | `brew install tsduck` |
| Windows | Installer `TSDuck-Win64-*.exe` von den TSDuck-Releases |

Prüfen: `tsp --version`. Der Helfer findet `tsp` über den Suchpfad; sonst Pfad mit `SA_TSP=/pfad/zu/tsp` setzen,
abschalten mit `SA_TSDUCK=off`.

---

## 9. Ohne Erweiterung: Helfer von Hand oder automatisch starten

**Von Hand:**

```bash
# Linux (Paket)
./start-helper.sh --allow-origin https://192.168.50.10:8443
# macOS / Windows
stream-analyzer helper --allow-origin https://192.168.50.10:8443
```

Ohne `--allow-origin` zeigt die Controller-Seite **„Controller im Helfer zulassen“**; ein Klick öffnet eine
Bestätigungsseite des Helfers, danach ist der Controller dauerhaft eingetragen.

**Automatisch beim Anmelden:**

* **Linux (systemd):** `~/.config/systemd/user/stream-analyzer-helper.service`
  ```ini
  [Unit]
  Description=StreamAnalyzer Helfer

  [Service]
  ExecStart=%h/Programme/stream-analyzer-helper-0.2.3-linux-x86_64/start-helper.sh
  Restart=on-failure

  [Install]
  WantedBy=default.target
  ```
  `systemctl --user enable --now stream-analyzer-helper`
* **macOS (launchd):** `~/Library/LaunchAgents/de.traxpoint.streamanalyzer.plist` mit
  `ProgramArguments` = `…/stream-analyzer`, `helper` und `RunAtLoad` = `true`, dann
  `launchctl load ~/Library/LaunchAgents/de.traxpoint.streamanalyzer.plist`.
* **Windows:** Aufgabenplanung → *Einfache Aufgabe* → Trigger *Bei Anmeldung* → Programm
  `%LOCALAPPDATA%\StreamAnalyzer\stream-analyzer.exe`, Argumente `helper`.

---

## 10. Prüfen, ob alles läuft

1. Popup der Erweiterung: Helfer **läuft**, Controller steht in der Liste.
2. Controller-Seite: oben rechts **„Helfer verbunden · <Version>“**.
3. Quelle starten, auf **Details** (ⓘ) im Fenster klicken:
   * `webcodecs` = der Browser dekodiert (GPU, wenn freigegeben – siehe Abschnitt 5),
   * `ffmpeg:vaapi`, `ffmpeg:cuda`, `ffmpeg:d3d11va`, `ffmpeg:videotoolbox` = Helfer dekodiert auf der GPU,
   * `ffmpeg:sw` = Helfer dekodiert in Software (Treiber fehlt oder Codec ohne Hardware-Unterstützung).
4. **Protokoll** öffnen: Meldungen zu Aussetzern, Fehlern, Schwarzbild, Standbild, Stille, Bitrate, TSDuck.
5. Auf der Kommandozeile: `stream-analyzer probe udp://@239.10.10.10:5000` zeigt, ob die Quelle überhaupt ankommt.

---

## 11. Fehlersuche

| Anzeige | Ursache | Lösung |
|---|---|---|
| Popup: **„nicht eingerichtet“** | Native Messaging fehlt oder Browser nicht neu gestartet | `install-browser.sh` bzw. `native-install` ausführen, Browser **ganz** beenden und neu starten |
| Popup: Fehler beim Starten, „Helfer antwortet nicht“ | Port 8765 belegt oder Bibliotheken fehlen | `helper.log` ansehen (Abschnitt 12); belegten Port prüfen: Linux/macOS `lsof -i :8765`, Windows `netstat -ano \| findstr 8765` |
| Popup zeigt „nicht eingerichtet“ nach Verschieben des Helfer-Ordners | Pfad im Manifest stimmt nicht mehr | `install-browser.sh` im neuen Ordner erneut ausführen |
| Seite: **„Helfer nicht erreichbar“**, Erweiterung startet ihn nicht | Seitenzugriff in der Erweiterung nicht erlaubt oder Adresse mit anderem Port zugelassen | Im Popup Controller entfernen, mit genauer Adresse (inkl. Port) neu zulassen und Zugriff erlauben |
| Seite: **„Controller nicht zugelassen“** | Adresse im Helfer fehlt | Im Popup zulassen oder Knopf „Controller im Helfer zulassen“ |
| Chrome/Edge: Seite erreicht den Helfer nicht | „Zugriff auf lokale Netzwerkgeräte“ abgelehnt | Schloss-Symbol in der Adresszeile → Website-Einstellungen → Lokales Netzwerk → **Zulassen** |
| Firefox: Erweiterung nach Neustart weg | nur temporär geladen | signierte Fassung installieren (4.3) |
| Linux Firefox als Flatpak: „nicht eingerichtet“ | Flatpak sperrt Native Messaging | Firefox als `.deb` oder Snap verwenden |
| Schwarzes Fenster, Zeit läuft | Quelle liefert, Codec wird nicht dargestellt | Details ansehen; ggf. Treiber (Abschnitt 6) |
| „Keine Daten“ / Aussetzer bei Multicast | IGMP, VLAN, Firewall | Abschnitt 7; `probe` auf der Kommandozeile |
| Bildfehler bei hoher Bitrate (Linux) | UDP-Puffer zu klein | `rmem_max` erhöhen (Abschnitt 7) |
| Hohe CPU-Last | Software-Dekodierung | Grafikbeschleunigung im Browser und Treiber prüfen (Abschnitte 5 und 6) |

---

## 12. Dateien, Protokolle, Deinstallation

| | Linux / macOS | Windows |
|---|---|---|
| Konfiguration | `~/.config/stream-analyzer/` | `%APPDATA%\stream-analyzer\` |
| Zugelassene Controller | `helper.json` | `helper.json` |
| Protokoll des Helfers (bei Start über die Erweiterung) | `helper.log` | `helper.log` |
| Analyse-Protokoll | `logs/analysis-JJJJ-MM-TT.jsonl` (30 Tage) | wie links |
| Native-Messaging-Startskript | `native-host.sh` | `native-host.bat` + Manifeste |

**Deinstallation:**

1. Erweiterung im Browser entfernen.
2. Native Messaging austragen: `./install-browser.sh --uninstall` bzw. `stream-analyzer native-install --uninstall`.
3. Helfer-Ordner und den Konfigurationsordner löschen.
4. Controller: `docker rm -f stream-analyzer` und, falls auch die Daten weg sollen, `docker volume rm sa-data`.
