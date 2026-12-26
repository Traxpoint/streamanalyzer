# StreamAnalyzer – Schnellanleitung

Für alle, die schnell zum Bild kommen wollen. Details, Sonderfälle und Fehlersuche stehen in der
[ausführlichen Anleitung](ANLEITUNG.md).

**So funktioniert es:** Der Controller (Docker, z. B. auf dem Align Controller) liefert nur die Oberfläche.
Die Ströme empfängt der **Helfer** auf deinem PC direkt von der Quelle; der Browser dekodiert auf der GPU.
Die **Firefox-Erweiterung** startet den Helfer bei Bedarf von selbst.

> **Debian 13 und Ubuntu 24.04:** Helfer als `.deb` und Firefox mit Erweiterung (Schritte 2 bis 5).
> **Alle anderen Systeme** (Windows, macOS, andere Linux-Distributionen): [VLC](https://www.videolan.org/vlc/)
> installieren, Controller-Seite öffnen, Quelle wählen, **▶** drücken und die geladene `.xspf`-Datei öffnen. Fertig.

## 1. Controller starten (einmal, Admin)

```bash
docker load -i stream-analyzer-0.3.3.app        # oder: docker pull ghcr.io/traxpoint/stream-analyzer:0.3.3
docker run -d --restart unless-stopped --name stream-analyzer -p 8443:8443 -v sa-data:/data stream-analyzer:0.3.3
```

`https://<controller>:8443` öffnen, Zertifikatswarnung bestätigen, mit **admin / password** anmelden und ein
eigenes Passwort vergeben (zweimal eingeben, das Augensymbol zeigt den Klartext). Unter **Quellen** die Ströme eintragen.

## 2. Helfer auf dem PC installieren

Fehlt der Helfer, bietet die Controller-Seite unter **Helfer installieren** das Paket und den Befehl dazu an:

```bash
sudo apt install ./stream-analyzer_0.3.3+ubuntu24.04_amd64.deb     # Debian 13: +deb13
```

Danach auf der Controller-Seite **Helfer starten** drücken. Mit der Erweiterung (Schritte 3 und 4) startet er von selbst.

## 3. Firefox-Erweiterung installieren

Signierte `…-firefox.xpi` aus dem GitHub-Release in Firefox ziehen. Zum Testen: `about:debugging#/runtime/this-firefox` →
**Temporäres Add-on laden** → `…-firefox.zip` aus den **Downloads**.

## 4. Controller in der Erweiterung zulassen

Symbol der Erweiterung anklicken → Adresse des Controllers (z. B. `https://192.168.50.10:8443`) →
**Zulassen** → Zugriff auf die Seite **erlauben**.

## 5. Loslegen

Controller-Seite neu laden. Oben rechts steht **„Helfer verbunden“** – die Seite hat den Helfer selbst gestartet.
Fenster (1/2/4/6) wählen, Quelle eintragen, ▶.

## Für beste Leistung (empfohlen)

* **Grafikbeschleunigung in Firefox an:** *Einstellungen → Allgemein → Leistung*.
* Video-Treiber `sudo apt install intel-media-va-driver-non-free vainfo` (Intel) bzw.
  `mesa-va-drivers vainfo` (AMD); UDP-Puffer vergrößern:
  `echo 'net.core.rmem_max=26214400' | sudo tee /etc/sysctl.d/90-streamanalyzer.conf && sudo sysctl --system`
* **Optional:** [TSDuck](https://tsduck.io) für die ETR-290-Prüfung von MPEG-TS.

**Ohne Erweiterung** (auch in Chrome oder Edge) geht es auch: **Helfer starten** drücken, dem Browser das Öffnen von
StreamAnalyzer **immer erlauben** und einmal **Controller im Helfer zulassen**. Oder im Fenster auf **VLC** klicken.

## Hilfe und Kontakt

<https://github.com/Traxpoint/streamanalyzer>
