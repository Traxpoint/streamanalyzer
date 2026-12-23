# StreamAnalyzer – Schnellanleitung

Für alle, die schnell zum Bild kommen wollen. Details, Sonderfälle und Fehlersuche stehen in der
[ausführlichen Anleitung](ANLEITUNG.md).

**So funktioniert es:** Der Controller (Docker, z. B. auf dem Align Controller) liefert nur die Oberfläche.
Die Ströme empfängt der **Helfer** auf deinem PC direkt von der Quelle; der Browser dekodiert auf der GPU.
Die **Browser-Erweiterung** startet den Helfer bei Bedarf von selbst.

> Installationspakete gibt es für **Debian/Ubuntu** (.deb), **Windows 10/11** (.msi) und **macOS** (.pkg) im
> GitHub-Release.

## 1. Controller starten (einmal, Admin)

```bash
docker load -i stream-analyzer-0.2.3.app        # oder: docker pull ghcr.io/traxpoint/stream-analyzer:0.2.3
docker run -d --restart unless-stopped --name stream-analyzer -p 8443:8443 -v sa-data:/data stream-analyzer:0.2.3
```

`https://<controller>:8443` öffnen, Zertifikatswarnung bestätigen, mit **admin / password** anmelden und ein
eigenes Passwort vergeben (zweimal eingeben, das Augensymbol zeigt den Klartext). Unter **Quellen** die Ströme eintragen.

## 2. Helfer auf dem PC einrichten

| | Linux (Debian/Ubuntu) | macOS | Windows 10/11 |
|---|---|---|---|
| Installieren | `sudo apt install ./stream-analyzer_0.2.3+ubuntu24.04_amd64.deb` (Debian 13: `+deb13`) | `stream-analyzer-0.2.3-macos-arm64.pkg` öffnen | `stream-analyzer-0.2.3-windows-x64.msi` ausführen |
| Für die Browser einrichten | Chromium/Firefox: schon erledigt. Chrome/Edge: `stream-analyzer native-install` | schon erledigt | schon erledigt |

Andere Linux-Distributionen: Archiv aus den **Downloads** der Oberfläche entpacken und `./install-browser.sh`
ausführen. Danach den Browser **neu starten**.

## 3. Erweiterung installieren

Die ZIP-Dateien gibt es in den **Downloads** der Oberfläche.

| Browser | So geht's |
|---|---|
| **Chrome** | `…-chromium.zip` in einen festen Ordner entpacken (oder den Ordner `extension` aus der Installation nehmen) → `chrome://extensions` → **Entwicklermodus** an → **Entpackte Erweiterung laden** → Ordner wählen |
| **Edge** | wie Chrome, Adresse `edge://extensions`, Schalter **Entwicklermodus** links unten |
| **Firefox** | dauerhaft nur als von Mozilla **signierte** Fassung. Zum Testen: `about:debugging#/runtime/this-firefox` → **Temporäres Add-on laden** → `…-firefox.zip` |

## 4. Controller in der Erweiterung zulassen

Symbol der Erweiterung anklicken → Adresse des Controllers (z. B. `https://192.168.50.10:8443`) →
**Zulassen** → Zugriff auf die Seite **erlauben**.

## 5. Loslegen

Controller-Seite neu laden. Oben rechts steht **„Helfer verbunden“** – die Seite hat den Helfer selbst gestartet.
Fenster (1/2/4/6) wählen, Quelle eintragen, ▶.

**Chrome/Edge:** Die Frage nach dem **Zugriff auf lokale Netzwerkgeräte** mit **Zulassen** beantworten – darüber
spricht die Seite mit dem Helfer.

## Für beste Leistung (empfohlen)

* **Grafikbeschleunigung im Browser an:** Chrome *Einstellungen → System*, Edge *Einstellungen → System und
  Leistung*, Firefox *Einstellungen → Allgemein → Leistung*.
* **Linux:** Video-Treiber `sudo apt install intel-media-va-driver-non-free vainfo` (Intel) bzw.
  `mesa-va-drivers vainfo` (AMD); UDP-Puffer vergrößern:
  `echo 'net.core.rmem_max=26214400' | sudo tee /etc/sysctl.d/90-streamanalyzer.conf && sudo sysctl --system`
* **Windows/macOS:** aktueller Grafiktreiber (macOS: nichts zu tun).
* **Optional:** [TSDuck](https://tsduck.io) für die ETR-290-Prüfung von MPEG-TS.

**Ohne Erweiterung** geht es auch: Helfer von Hand starten mit
`./start-helper.sh --allow-origin https://<controller>:8443` (Linux) bzw.
`stream-analyzer helper --allow-origin https://<controller>:8443`.
