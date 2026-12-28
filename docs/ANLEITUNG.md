# StreamAnalyzer – Ausführliche Anleitung

Diese Anleitung beschreibt die Einrichtung von Controller, Helfer und Firefox-Erweiterung unter **Debian** und
**Ubuntu** sowie die Wiedergabe mit **VLC** auf allen anderen Systemen. Die Kurzfassung steht in der
[Schnellanleitung](SCHNELLANLEITUNG.md).

Stand: Version 0.3.6.

## Inhalt

1. [Überblick](#1-überblick)
2. [Controller einrichten](#2-controller-einrichten)
3. [Helfer einrichten](#3-helfer-einrichten)
4. [Firefox-Erweiterung](#4-firefox-erweiterung)
5. [Browser vorbereiten](#5-browser-vorbereiten)
6. [GPU und Treiber](#6-gpu-und-treiber)
7. [Netzwerk und Firewall](#7-netzwerk-und-firewall)
8. [TSDuck (optional)](#8-tsduck-optional)
9. [Ohne Erweiterung: Helfer von Hand oder automatisch starten](#9-ohne-erweiterung-helfer-von-hand-oder-automatisch-starten)
10. [Prüfen, ob alles läuft](#10-prüfen-ob-alles-läuft)
11. [Fehlersuche](#11-fehlersuche)
12. [Dateien, Protokolle, Deinstallation](#12-dateien-protokolle-deinstallation)
13. [Wiedergabe mit VLC (Windows, macOS, andere)](#13-wiedergabe-mit-vlc-windows-macos-andere)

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
| **Erweiterung** | in Firefox | Startet/beendet den Helfer über Native Messaging, verwaltet zugelassene Controller. Empfängt keine Medien. |

Warum es den Helfer braucht: Browser (auch Erweiterungen) können weder UDP/Multicast, SRT oder RTSP empfangen
noch FFmpeg ausführen. Wo es kein Helfer-Paket gibt, übernimmt **VLC** Empfang und Anzeige (Abschnitt 13).

### Unterstützte Systeme

| System | Wiedergabe | Analyse, Protokoll, 6 Fenster |
|---|---|---|
| Debian 13, Ubuntu/TUXEDO OS 24.04 (amd64) | Helfer (`.deb`) + Firefox ab 140 mit Erweiterung | ja |
| wie oben, ohne Erweiterung oder anderer Browser | **Helfer starten** auf der Controller-Seite (Abschnitt 9) oder VLC | mit Helfer |
| Windows, macOS, andere Linux-Distributionen | VLC (Abschnitt 13) | nein |

---

## 2. Controller einrichten

### 2.1 Docker-Host

```bash
# Variante A: aus der .app-Datei (Release-Anhang)
docker load -i stream-analyzer-0.3.6.app
# Variante B: aus der GitHub-Container-Registry
docker pull ghcr.io/traxpoint/stream-analyzer:0.3.6 && docker tag ghcr.io/traxpoint/stream-analyzer:0.3.6 stream-analyzer:0.3.6
# Variante C: aus dem Quelltext selbst bauen (amd64)
git clone https://github.com/Traxpoint/streamanalyzer && cd streamanalyzer && git checkout v0.3.6
docker build --pull --no-cache-filter runtime -t stream-analyzer:0.3.6 .

docker run -d --restart unless-stopped --name stream-analyzer \
  -p 8443:8443 -v sa-data:/data stream-analyzer:0.3.6
```

* Aufruf: `https://<adresse>:8443`. Das Zertifikat ist selbstsigniert; die Warnung einmal bestätigen oder ein
  eigenes Zertifikat einbinden (`-e TLS_CERT=/data/cert.pem -e TLS_KEY=/data/key.pem`).
* Erste Anmeldung: **admin / password**, danach wird ein neues Passwort verlangt (zweimal eingeben).
  Das Augensymbol im Feld zeigt das Passwort im Klartext.
* **Quellen** (nur Admins): Name, Gruppe, Adresse, z. B. `udp://@239.10.10.10:5000`, `srt://kamera:9000`,
  `rtsp://encoder/stream`.
* **Aktualisieren:** neues Image laden, Container mit `docker rm -f stream-analyzer` entfernen und mit demselben
  `docker run`-Befehl neu anlegen. Das Volume `sa-data` (Benutzer, Quellen, Layouts) bleibt erhalten.
* **Sicherheitsupdates:** Das Image in der GitHub-Container-Registry wird jede Woche mit den aktuellen Paketen von Debian
  (vor allem FFmpeg) neu gebaut, auch ohne neue Version und unter derselben Versionsnummer. Dafür Variante B wiederholen
  und den Container wie beim Aktualisieren neu anlegen. Die `.app` am Release (Variante A) bleibt auf dem Stand des
  Veröffentlichungstags; ein selbst gebautes Image erneuert `docker build --pull --no-cache -t stream-analyzer:0.3.6 .`

**Hinter einem Reverse-Proxy:** Mit `-e TLS_MODE=off` übernimmt der Proxy HTTPS. Ein Unterpfad geht über
`-e BASE_PATH=/stream-analyzer`, oder der Proxy teilt ihn per `X-Forwarded-Prefix` mit; ob er ihn beim Weiterreichen
abschneidet, ist egal. Statusprüfung ohne Anmeldung: `/health`.

### 2.2 NETGEAR Align Controller

Der Align Controller installiert nur Pakete aus dem **NETGEAR Align AppHub**. Die `.app` aus dem Release ist ein
Docker-Image für Docker-Hosts und lässt sich dort nicht installieren. StreamAnalyzer ist im AppHub noch nicht verfügbar.

Das Image ist für den Betrieb als App vorbereitet und erkennt ihn selbst: Der Controller übernimmt HTTPS, die Oberfläche
liegt unter einem Unterpfad der Controller-Adresse. Einzustellen ist nichts. Im Helfer und in der Erweiterung wird wie sonst
die Adresse des Controllers ohne Unterpfad zugelassen.

Das wöchentlich neu gebaute Image aus 2.1 kommt deshalb nicht von selbst auf den Align Controller. Sicherheitsupdates
brauchen dort ein neues Paket im AppHub, das auf dem Controller installiert wird.

---

## 3. Helfer einrichten

Die Installationspakete stehen in den **Downloads** der Controller-Oberfläche und im GitHub-Release
(`Traxpoint/streamanalyzer` → *Releases*).

### 3.1 Debian und Ubuntu (.deb)

| System | Paket |
|---|---|
| Debian 13 „trixie“ | `stream-analyzer_0.3.6+deb13_amd64.deb` |
| Ubuntu 24.04, TUXEDO OS 24.04, Linux Mint 22 | `stream-analyzer_0.3.6+ubuntu24.04_amd64.deb` |

```bash
sudo apt install ./stream-analyzer_0.3.6+ubuntu24.04_amd64.deb
```

Das Paket folgt den Debian-Regeln: FFmpeg kommt aus den Paketquellen der Distribution, das Programm liegt in
`/usr/bin/stream-analyzer`, die Handbuchseite unter `man stream-analyzer`, die Anleitungen unter
`/usr/share/doc/stream-analyzer/`. Native Messaging ist systemweit für **Firefox** eingerichtet.
Entfernen: `sudo apt remove stream-analyzer`.

**Über die Controller-Seite:** Fehlt der Helfer, zeigt sie **Helfer installieren**: Paket für das eigene System anklicken,
den angezeigten Befehl kopieren und im Terminal ausführen (oder die geladene Datei öffnen). Installieren muss immer der
Nutzer selbst mit seinem Passwort, eine Webseite kann und darf das nicht. Ist die Erweiterung eingerichtet, startet der
Helfer wenige Sekunden nach der Installation von selbst, sonst mit **Helfer starten**.

**Sicherheitsupdates unter Ubuntu 24.04:** FFmpeg und libsrt stammen dort aus dem Bereich *universe*. Korrekturen dafür
verteilt Ubuntu nur über [Ubuntu Pro](https://ubuntu.com/pro) (für Privatpersonen kostenlos):
`sudo pro attach`, danach wie gewohnt `sudo apt upgrade`. Debian 13 liefert sie ohne Anmeldung.

Im Anwendungsmenü startet **StreamAnalyzer** den Helfer und öffnet seine Seite im Browser.

**Anzeige in Discover (KDE):** Beim Öffnen der `.deb`-Datei stehen dort „Unbekannter Autor“, „Lizenz: Unbekannt“ und
„Voller Zugriff“. Das zeigt Discover bei jeder `.deb`-Datei, unabhängig vom Inhalt. Nach der Installation erscheinen
Autor (Traxpoint) und Lizenz (GPL-3.0-or-later); „Voller Zugriff“ bleibt bei allen Paketen dieser Art stehen. Worauf das
Programm tatsächlich zugreift, steht in Abschnitt 12.

**Andere Distributionen, Windows, macOS:** kein Helfer-Paket, Wiedergabe mit VLC (Abschnitt 13).

**Firefox als Flatpak** wird nicht unterstützt (Native Messaging ist dort gesperrt) – Firefox aus dem Paket
oder als Snap nehmen.

### 3.2 Aus dem Quelltext bauen

Für Entwickler: siehe README (*Entwicklung*), danach einmal `stream-analyzer native-install` ausführen (richtet
Firefox für den aktuellen Benutzer ein).

---

## 4. Firefox-Erweiterung

Die ZIP-Datei steht in den **Downloads** der Controller-Oberfläche und im GitHub-Release:
`stream-analyzer-extension-0.3.6-firefox.zip` (unsigniert, ID `streamanalyzer@traxpoint.de`). Die von Mozilla
signierte `stream-analyzer-extension-0.3.6-firefox.xpi` gibt es nur im GitHub-Release.

### 4.1 Installieren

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

### 4.2 Verteilung im Unternehmen

Signierte `.xpi` per Richtlinie `ExtensionSettings` (`installation_mode: force_installed`).

### 4.3 Controller zulassen

1. Auf das Symbol der Erweiterung klicken. Oben steht der Zustand des Helfers (**läuft**, **gestoppt** oder
   **nicht eingerichtet**).
2. Unter **Zugelassene Controller** die Adresse mit Port eintragen (ist der Controller im aktuellen Tab
   geöffnet, ist sie schon vorausgefüllt), z. B. `https://192.168.50.10:8443` → **Zulassen**.
3. Die Frage nach dem Zugriff auf die Seite **erlauben**. Nur damit kann die Controller-Seite den Helfer selbst
   starten. (Firefox schließt dabei manchmal das Popup – die Zulassung ist trotzdem gespeichert.)

Danach: Controller-Seite neu laden → der Helfer startet von selbst, oben rechts steht **„Helfer verbunden“**.
Im Popup lässt sich der Helfer jederzeit **starten** und **beenden**.

Was die Controller-Seite darf: nur den Zustand abfragen und den Helfer starten. Zulassen, Entfernen und Beenden
gehen nur über das Popup. Controller müssen über `https://` laufen (Ausnahme: `localhost`); in privaten Fenstern ist die
Erweiterung nicht aktiv.

### 4.4 Datenschutz und Regeln von Mozilla

**Welche Daten die Erweiterung verwendet**

* **Adressen der zugelassenen Controller:** gespeichert in Firefox und an den StreamAnalyzer-Helfer auf demselben PC
  übergeben (`helper.json`), damit er nur diese Seiten bedient. Das geschieht erst beim Klick auf **Zulassen**;
  **Entfernen** löscht die Adresse an beiden Stellen. Firefox führt das bei der Installation als „Browser-Aktivitäten“.
* **Zustand des Helfers:** Eine zugelassene Controller-Seite erfährt, dass die Erweiterung installiert ist (mit
  Version) und ob der Helfer läuft. Adressen anderer Controller, Pfade und Fehlertexte erhält sie nicht.
* Es gibt keine Statistik, keine Werbung und keine Übertragung an Traxpoint oder Dritte.

**Berechtigungen:** `nativeMessaging` (Helfer starten und beenden), `storage` (Controller-Liste), `scripting` (Brücke auf
zugelassenen Seiten), `activeTab` (Adresse des aktuellen Tabs vorschlagen); Zugriff auf eine Seite nur nach Nachfrage.

**Für den Herausgeber:** Es gelten der
[Vertrag](https://extensionworkshop.com/documentation/publish/firefox-add-on-distribution-agreement/) und die
[Richtlinien](https://extensionworkshop.com/documentation/publish/add-on-policies/) von Mozilla. Den Vertrag muss der
Inhaber des Mozilla-Kontos selbst annehmen. Er ist dort für Angaben, Rechte und Support verantwortlich. Die
Prüfhinweise für Mozilla stehen in `packaging/extension/amo-metadata.json` und gehen beim Signieren mit.

---

## 5. Browser vorbereiten

| Einstellung | Firefox |
|---|---|
| Grafikbeschleunigung | *Einstellungen → Allgemein → Leistung → „Hardwarebeschleunigung verwenden, wenn verfügbar“* |
| Prüfen | `about:support` → „Media“ / „HARDWARE_VIDEO_DECODING“ |
| Ton | Wiedergabe-Symbol in der Adresszeile → Ton zulassen |

VA-API ist bei Intel und AMD ab Firefox 115 eingeschaltet, sobald der Treiber da ist (siehe Abschnitt 6).
In Chrome oder Edge (ohne Erweiterung) beim ersten Öffnen den **Zugriff auf lokale Netzwerkgeräte** zulassen.

---

## 6. GPU und Treiber

Die Hardware wird an zwei Stellen genutzt:

* **Im Browser (WebCodecs):** H.264, HEVC (je nach Browser/System), VP9, AV1, AAC, Opus. Das ist der
  Normalfall.
* **Im Helfer (FFmpeg):** für alles, was der Browser nicht kann (z. B. MPEG-2, AC-3, ProRes, JPEG 2000). Der
  Helfer probiert der Reihe nach CUDA und VA-API und fällt sonst auf Software zurück.

| GPU | Pakete (Ubuntu/Debian) | Prüfen |
|---|---|---|
| Intel (ab Broadwell) | `sudo apt install intel-media-va-driver-non-free vainfo` | `vainfo` listet H.264/HEVC mit `VAEntrypointVLD` |
| Intel (ältere) | `sudo apt install i965-va-driver vainfo` | wie oben |
| AMD | `sudo apt install mesa-va-drivers vainfo` | wie oben |
| NVIDIA | proprietärer Treiber (`sudo ubuntu-drivers install`), für den Browser zusätzlich `nvidia-vaapi-driver` | `nvidia-smi`; der Helfer nutzt CUDA |

Bei Laptops mit zwei GPUs entscheidet der Browser selbst.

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

---

## 8. TSDuck (optional)

Mit [TSDuck](https://tsduck.io) prüft der Helfer MPEG-TS über UDP/RTP zusätzlich auf Continuity-Fehler und
PCR-Jitter (ETR 290). Ohne TSDuck laufen alle übrigen Prüfungen trotzdem.

`.deb` von den [TSDuck-Releases](https://github.com/tsduck/tsduck/releases) laden (Ubuntu 24.04:
`tsduck_*.ubuntu24_amd64.deb`) und mit `sudo apt install ./tsduck_*.deb` installieren.

Prüfen: `tsp --version`. Der Helfer findet `tsp` über den Suchpfad; sonst Pfad mit `SA_TSP=/pfad/zu/tsp` setzen,
abschalten mit `SA_TSDUCK=off`.

---

## 9. Ohne Erweiterung: Helfer von Hand oder automatisch starten

**Über die Controller-Seite (jeder Browser):** **Helfer starten** drücken. Der Browser fragt, ob die Seite StreamAnalyzer
öffnen darf. Mit „immer erlauben“ startet der Helfer beim nächsten Öffnen der Seite ohne Rückfrage. Danach einmal
**Controller im Helfer zulassen**.

Dahinter steht die Adresse `streamanalyzer:start`, die das Paket beim System anmeldet. Sie enthält keine Angaben und
startet nur den Helfer; bedient werden weiterhin nur zugelassene Controller.

**Von Hand:**

```bash
stream-analyzer helper --allow-origin https://192.168.50.10:8443
```

Ohne `--allow-origin` zeigt die Controller-Seite **„Controller im Helfer zulassen“**; ein Klick öffnet eine
Bestätigungsseite des Helfers, danach ist der Controller dauerhaft eingetragen.

**Automatisch beim Anmelden** (systemd): `~/.config/systemd/user/stream-analyzer-helper.service`

```ini
[Unit]
Description=StreamAnalyzer Helfer

[Service]
ExecStart=/usr/bin/stream-analyzer helper
Restart=on-failure

[Install]
WantedBy=default.target
```

`systemctl --user enable --now stream-analyzer-helper`

---

## 10. Prüfen, ob alles läuft

1. Popup der Erweiterung: Helfer **läuft**, Controller steht in der Liste.
2. Controller-Seite: oben rechts **„Helfer verbunden · <Version>“**.
3. Quelle starten, auf **Details** (ⓘ) im Fenster klicken:
   * `webcodecs` = der Browser dekodiert (GPU, wenn freigegeben – siehe Abschnitt 5),
   * `ffmpeg:vaapi`, `ffmpeg:cuda` = Helfer dekodiert auf der GPU,
   * `ffmpeg:sw` = Helfer dekodiert in Software (Treiber fehlt oder Codec ohne Hardware-Unterstützung).
4. **Protokoll** öffnen: Meldungen zu Aussetzern, Fehlern, Schwarzbild, Standbild, Stille, Bitrate, TSDuck.
5. Auf der Kommandozeile: `stream-analyzer probe udp://@239.10.10.10:5000` zeigt, ob die Quelle überhaupt ankommt.

---

## 11. Fehlersuche

| Anzeige | Ursache | Lösung |
|---|---|---|
| Popup: **„nicht eingerichtet“** | Native Messaging fehlt oder Browser nicht neu gestartet | Paket installieren (3.1); bleibt die Anzeige, Firefox **ganz** beenden und neu starten |
| Popup: Fehler beim Starten, „Helfer antwortet nicht“ | Port 8765 belegt oder Bibliotheken fehlen | `helper.log` ansehen (Abschnitt 12); belegten Port prüfen: `lsof -i :8765` |
| Seite: **„Helfer nicht erreichbar“**, Erweiterung startet ihn nicht | Seitenzugriff in der Erweiterung nicht erlaubt oder Adresse mit anderem Port zugelassen | Im Popup Controller entfernen, mit genauer Adresse (inkl. Port) neu zulassen und Zugriff erlauben |
| Seite: **„Der Helfer ist nicht gestartet“** | Paket fehlt, ist älter als diese Funktion, oder die Nachfrage des Browsers wurde abgelehnt | Aktuelles Paket installieren (3.1), erneut **Helfer starten** und das Öffnen erlauben |
| Seite: **„Controller nicht zugelassen“** | Adresse im Helfer fehlt | Im Popup zulassen oder Knopf „Controller im Helfer zulassen“ |
| Chrome/Edge: Seite erreicht den Helfer nicht | „Zugriff auf lokale Netzwerkgeräte“ abgelehnt | Schloss-Symbol in der Adresszeile → Website-Einstellungen → Lokales Netzwerk → **Zulassen** |
| Firefox: Erweiterung nach Neustart weg | nur temporär geladen | signierte Fassung installieren (4.1) |
| Firefox als Flatpak: „nicht eingerichtet“ | Flatpak sperrt Native Messaging | Firefox als `.deb` oder Snap verwenden |
| Schwarzes Fenster, Zeit läuft | Quelle liefert, Codec wird nicht dargestellt | Details ansehen; ggf. Treiber (Abschnitt 6) |
| „Keine Daten“ / Aussetzer bei Multicast | IGMP, VLAN, Firewall | Abschnitt 7; `probe` auf der Kommandozeile |
| Bildfehler bei hoher Bitrate (Linux) | UDP-Puffer zu klein | `rmem_max` erhöhen (Abschnitt 7) |
| Hohe CPU-Last | Software-Dekodierung | Grafikbeschleunigung im Browser und Treiber prüfen (Abschnitte 5 und 6) |

---

## 12. Dateien, Protokolle, Deinstallation

| | Pfad |
|---|---|
| Konfiguration | `~/.config/stream-analyzer/` |
| Zugelassene Controller | `helper.json` |
| Protokoll des Helfers (bei Start über die Erweiterung) | `helper.log` |
| Analyse-Protokoll | `logs/analysis-JJJJ-MM-TT.jsonl` (30 Tage) |

Protokolle sind nur für den eigenen Benutzer lesbar, Zugangsdaten in Quell-Adressen erscheinen darin als `***`.
Bis 0.3.1 standen sie im Klartext: Wer Quellen mit Passwort benutzt hat, löscht nach dem Update `helper.log` und den
Ordner `logs`, auf dem Controller den Ordner `/data/events`.

**Dateizugriff:** Das Programm läuft mit den Rechten des angemeldeten Benutzers, ohne Systemdienst, und beschränkt sich
ab Linux 5.13 zusätzlich selbst (Landlock):

* **Schreiben** nur im Konfigurationsordner, beim Controller nur im Datenordner.
* **Lesen** von Systemordnern, Datenträgern und den sichtbaren Dateien und Ordnern im Home (für die Wiedergabe von
  Dateien). Versteckte Ordner wie `~/.ssh` oder Browserprofile sowie die Ordner anderer Benutzer bleiben gesperrt.
* **Geräte** nur zur Grafikbeschleunigung, nicht Kamera oder Mikrofon.
* **Netzwerk** ist nicht beschränkt, weil Quellen überall liegen können.

Ein neuer Ordner direkt im Home ist erst nach einem Neustart des Helfers lesbar. Abschalten zum Testen:
`SA_SANDBOX=off stream-analyzer helper`.

**Deinstallation:**

1. Erweiterung in Firefox entfernen.
2. `sudo apt remove stream-analyzer`; wer `native-install` benutzt hat, vorher `stream-analyzer native-install --uninstall`.
3. Den Konfigurationsordner löschen.
4. Controller: `docker rm -f stream-analyzer` und, falls auch die Daten weg sollen, `docker volume rm sa-data`.

**Umstieg von 0.2.x:** Die Pakete für Windows und macOS, das Linux-Archiv und die Erweiterung für Chrome/Edge gibt es
nicht mehr. Unter Windows und macOS den alten Helfer deinstallieren und VLC nehmen; die Controller-Seite spricht
ihn dort ab 0.3.0 nicht mehr an.

---

## 13. Wiedergabe mit VLC (Windows, macOS, andere)

1. [VLC von videolan.org](https://www.videolan.org/vlc/) installieren.
2. Controller-Seite öffnen, anmelden, in einem Fenster die Quelle wählen und **▶** (oder **VLC**) drücken.
3. Der Browser lädt eine kleine Datei `vlc-<name>.xspf`. Diese öffnen – VLC startet und empfängt die Quelle direkt.
   In Chrome und Edge lässt sich im Menü des Downloads „Dateien dieses Typs immer öffnen“ einschalten, in Firefox
   *Einstellungen → Allgemein → Anwendungen*; danach genügt ein Klick auf ▶.

Öffnet sich ein anderes Programm: Rechtsklick auf die Datei → *Öffnen mit* → VLC → immer verwenden. Oder die im Fenster
angezeigte Adresse in VLC unter *Medien → Netzwerkstream öffnen* (macOS: *Ablage → Netzwerk öffnen*) eintragen.

Die Oberfläche übersetzt die Adressen für VLC: Multicast bekommt das nötige `@`, SRT-Latenz wird von Mikro- in
Millisekunden umgerechnet, FFmpeg-eigene Angaben fallen weg.

| Quelle | VLC (videolan.org, Windows/macOS) | VLC aus Debian/Ubuntu |
|---|---|---|
| UDP/Multicast, RTP, SRT (Caller, auch mit Passwort), HLS/HTTP | ja | ja |
| RTSP | ja | nein (dort ohne RTSP gebaut) – Helfer oder VLC als Snap |
| SRT als Listener (`mode=listener`) | ab VLC 3.0.24 | erst mit VLC 3.0.24 |
| RIST, RTSPS | nein | nein |

* **Firewall:** Beim ersten Empfang von UDP, RTP oder SRT fragt Windows bzw. macOS → für VLC **zulassen**.
* **Multicast mit mehreren Netzwerkkarten:** VLC nimmt die Karte, die das System für Multicast wählt. Kommt kein Bild,
  die andere Karte (z. B. WLAN) testweise abschalten.
* Mit VLC gibt es keine Analyse, kein Protokoll und kein gemeinsames Raster – dafür ist der Helfer nötig.

---

## 14. Hilfe und Kontakt

Fragen, Fehler und Wünsche: <https://github.com/Traxpoint/streamanalyzer>
