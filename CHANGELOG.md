# Changelog

## 0.3.6 – 2026-12-28

- Vorbereitet für den Betrieb als App auf dem NETGEAR Align Controller: Die Oberfläche läuft auch unter einem Unterpfad
  (automatisch, per `BASE_PATH` oder `X-Forwarded-Prefix`), HTTPS übernimmt dort der Controller, `/health` dient als
  Statusprüfung. Im NETGEAR Align AppHub ist StreamAnalyzer noch nicht verfügbar.
- Hinter einem HTTPS-Proxy ist das Anmelde-Cookie jetzt als `Secure` markiert, und die Anmeldung klappt auch, wenn der
  Proxy den Host-Header ersetzt.
- Jedes Release nennt in `stream-analyzer-<version>-image.txt` das Container-Image mit seinem sha256-Digest.

## 0.3.5 – 2026-12-28

- Formaterkennung genauer (`probe`, `analyze`, Details im Fenster): Bittiefe (`bit_depth`), HDR-Art (`hdr`: HDR10, HLG,
  Dolby Vision; HDR10+ nur mit `probe`) und Tonvariante (`variant`: Dolby Atmos, DTS-HD MA, DTS:X, HE-AAC, xHE-AAC …).
- MPEG-H 3D Audio und manche DTS-HD-Ströme in MPEG-TS erschienen als MP3. Sie werden jetzt richtig benannt und als nicht
  abspielbar markiert; das Fenster nimmt eine andere Tonspur, falls vorhanden.
- AV1 aus MP4 blieb im Browser schwarz: Vor jedem Schlüsselbild standen Bytes, die nicht in den Strom gehören.
- VP9 und AV1 mit 10 oder 12 Bit sowie VP9 mit 4:2:2/4:4:4 bekommen die richtige WebCodecs-Kennung (bisher immer 8 Bit),
  xHE-AAC `mp4a.40.42` statt AAC-LC.

## 0.3.4 – 2026-12-26

- FFmpeg im Docker-Image bleibt das Paket aus Debian 13. Ein Neubau holt jetzt immer die aktuellen Sicherheitsupdates,
  auch wenn Docker ältere Schichten zwischengespeichert hat (`--no-cache-filter runtime`); die Tests prüfen das.
- Entwicklung auf aktuelle Releases gehoben: Rust-Bibliotheken (u. a. socket2 0.6), Rust für Format- und Clippy-Prüfung,
  GitHub Actions, Windows Server 2025 für die VLC-Tests.

## 0.3.3 – 2026-12-26

- Helfer startet leichter: Läuft er nicht, startet ihn die Controller-Seite auch ohne Erweiterung und in jedem Browser
  (**Helfer starten**, Adresse `streamanalyzer:start`). Der Browser fragt einmal nach, mit „immer erlauben“ startet der
  Helfer beim nächsten Öffnen der Seite von selbst.
- Fehlt der Helfer, bietet die Seite die Installation an: Paket für Ubuntu 24.04 oder Debian 13 und der passende Befehl
  zum Kopieren. Mit der Erweiterung startet er nach der Installation ohne weiteren Klick. Bisher zeigte die Seite dort
  nur einen Startknopf, der nicht helfen konnte. Auch das Popup der Erweiterung führt jetzt zur Installation.
- Debian/Ubuntu-Paket: Autor (Traxpoint), Lizenz (GPL-3.0-or-later), Beschreibung und Symbol stehen als AppStream-Daten
  im Paket; Discover und GNOME Software zeigen sie nach der Installation. Neu ist ein Eintrag im Anwendungsmenü, der den
  Helfer startet und seine Seite öffnet.
- Sicherheit: Helfer und Controller beschränken ihren Dateizugriff selbst (Landlock, ab Linux 5.13). Geschrieben wird nur
  im eigenen Konfigurations- bzw. Datenordner, versteckte Ordner wie `~/.ssh` sind nicht lesbar (Anleitung, Abschnitt 12).

## 0.3.2 – 2026-12-24

- Sicherheit:
  * Lokale Dateien öffnet der Helfer nur noch über seine eigene Seite, nicht mehr für zugelassene Controller.
  * Die Login-Bremse gilt auch für gleichzeitige Versuche; ihre Tabelle kann nicht mehr unbegrenzt wachsen.
  * Zugangsdaten in Quell-Adressen erscheinen in Protokollen als `***`, Protokolle sind nur noch für den eigenen
    Benutzer lesbar. Ältere Protokolle bitte löschen (Anleitung, Abschnitt 12).
  * Protokolle werden auch im Dauerbetrieb nach 30 Tagen gelöscht.
  * Das Docker-Image basiert auf Debian 13 statt Ubuntu 24.04 und bekommt damit freie Sicherheitsupdates für FFmpeg.
- Hilfe und Kontakt: https://github.com/Traxpoint/streamanalyzer steht in der Hilfe, im Popup der Erweiterung,
  auf der Handbuchseite, in den Anleitungen und in den Angaben für Mozilla.
- Anleitung zum Selberbauen des Docker-Images; das Image nennt Quelltext und Lizenz.
- Prüfhinweise für Mozilla verweisen auf das öffentliche Repository.

## 0.3.1 – 2026-12-24

- Firefox-Erweiterung an die Richtlinien und den Vertrag von Mozilla angepasst:
  * Die Controller-Seite erfährt nur noch, ob der Helfer läuft. Bisher gingen auch die Adressen anderer Controller,
    Versionen und Fehlertexte mit Pfaden an die Seite. Andere Ports desselben Rechners sehen die Erweiterung nicht mehr.
  * Firefox zeigt bei der Installation an, dass Controller-Adressen an den Helfer gehen; das Popup erklärt es
    ebenfalls. Dafür ist Firefox 140 nötig.
  * Controller nur noch über `https://` (Ausnahme: `localhost`), nicht in privaten Fenstern. „Entfernen“ gibt auch
    den Zugriff auf die Seite zurück.
  * Fehler behoben: Beim Zulassen fragte Firefox nicht nach dem Zugriff auf die Seite, der Controller konnte den
    Helfer deshalb nicht selbst starten.
  * Datenschutzhinweis in der Anleitung (4.4), Prüfhinweise für Mozilla in `packaging/extension/amo-metadata.json`.

## 0.3.0 – 2026-12-23

- Pakete nur noch für Debian 13 und Ubuntu 24.04, Erweiterung nur noch für Firefox. Entfallen: MSI (Windows),
  `.pkg` (macOS), Linux-Archiv, Chrome/Edge-Erweiterung. Alte Chromium-Einträge räumen `.deb` und `native-install` auf.
- Alle anderen Systeme spielen mit VLC: ▶ auf der Controller-Seite erzeugt eine `.xspf`-Datei mit passend
  übersetzter Adresse. Der Knopf „VLC“ steht in jedem Fenster auch unter Debian und Ubuntu.
- Der Controller bietet die `.deb` für beide Distributionen in den Downloads an.
- Tests öffnen echte UDP-, RTP-, SRT-, RTSP- und HLS-Ströme in VLC (Linux, Windows, macOS).
- Anmeldung: Das neue Passwort muss beim Ändern wiederholt werden; ein Augensymbol in jedem Passwortfeld zeigt
  die Eingabe im Klartext.
- Firefox-Erweiterung: Workflow und Skript lassen sie von Mozilla signieren („nicht gelistet“) und hängen die
  installierbare `.xpi` an das Release.
- Die `.app` und die Anleitungen hängt jetzt der Container-Workflow an das Release.

## 0.2.3 – 2026-12-21

- Installationspakete für den Helfer:
  * Debian 13 und Ubuntu 24.04: `.deb` nach Debian-Regeln (debhelper 13, DEP-5-Copyright, Handbuchseite,
    lintian ohne Fehler), Native Messaging für Chromium und Firefox systemweit.
  * Windows 10 und 11 (x64): MSI mit FFmpeg-DLLs, Startmenü-Einträgen und Native Messaging für Chrome, Edge
    und Firefox (HKLM).
  * macOS (aktuelle Version, Apple Silicon): `.pkg` mit gebündelten FFmpeg-Bibliotheken, Native Messaging für
    Chrome, Edge, Chromium und Firefox, `uninstall.sh`.
- Der Browser startet den Native-Messaging-Host jetzt direkt mit `stream-analyzer` (kein Startskript nötig);
  neuer versteckter Befehl `native-manifest` für Paketbau.
- Anleitungen um die Pakete ergänzt.

## 0.2.2 – 2026-12-21

- Docker-Statusprüfung repariert: Der Container wurde als „unhealthy“ gemeldet, obwohl er lief
  (`/dev/tcp` gibt es in `/bin/sh` unter Ubuntu nicht). Neuer Befehl `stream-analyzer healthcheck`
  fragt `/healthz` über HTTPS bzw. HTTP ab; HEALTHCHECK in beiden Dockerfiles nutzt ihn.

## 0.2.1 – 2026-12-21

- Hilfe in der App (F1 oder ?-Knopf): Überblick, Bedienung, Quellen, Messwerte, Analyse, Tastenkürzel,
  Fehlersuche und Info (Version, Helfer, WebCodecs, Erweiterung), Deutsch und Englisch.
- Schnellanleitung und ausführliche Anleitung für Linux, macOS und Windows mit Chrome, Edge und Firefox
  (`docs/`, auch im Helfer-Paket).

## 0.2.0 – 2026-12-21

- Browser-Erweiterung für Chrome, Edge und Firefox (`extension/`): startet und beendet den Helfer über
  Native Messaging, verwaltet zugelassene Controller; die Controller-Seite startet den Helfer selbst.
- `stream-analyzer native-host` und `native-install [--uninstall] [--chrome-id] [--firefox-id]`,
  `install-browser.sh` im Helfer-Paket, Erweiterungs-Pakete unter den Downloads des Controllers.
- Helfer: übernimmt Änderungen an `helper.json` ohne Neustart; `/api/shutdown` mit Schlüssel aus `helper.token`.

## 0.1.0 – 2026-12-21

Erste Version.

- Docker-Image (Benutzer/Gruppe 10001) und `.app`-Datei per `build-app.sh` (`--prebuilt` ohne Paketquellen), `app.json`.

- Multiview im Browser mit 1, 2, 4 oder 6 Fenstern, je Fenster Quelle, Start/Stopp, Ton an/aus,
  Lautstärke, Details/Messwerte, Vollbild und Pegelanzeige.
- Helfer für den PC des Nutzers: Empfang mit FFmpeg (SRT, RTP, UDP/Multicast, RTSP, HLS, Dateien) direkt
  von der Quelle, Weitergabe an den Browser über 127.0.0.1, Dekodierung per WebCodecs auf der GPU;
  Ersatzweg mit lokaler FFmpeg-Dekodierung (mit Hardware-Beschleunigung, wenn verfügbar).
- Controller-Modus für den Align Controller: Anmeldung, Quellen, Layouts je Benutzer, zentrales
  Ereignisprotokoll, Download des Helfers. Keine Mediendaten über den Controller.
- Stream-Analyse: Aussetzer, beschädigte Pakete, Zeitsprünge, Dekodierfehler, Schwarzbild, Standbild,
  Stille, Übersteuerung, Bitratenabfall, Auflösungswechsel; optional TSDuck (Continuity, PCR-Jitter).
- Kommandozeile: `probe`, `analyze`, `ts-check` (eigener TR-101-290-Prüfer).
- Protokoll als JSON-Zeilen (Helfer und Controller), Anzeige, Filter und CSV-Export in der Oberfläche.
