# StreamAnalyzer – Schnellanleitung

Für alle, die schnell zum Bild kommen wollen. Details, Sonderfälle und Fehlersuche stehen in der
[ausführlichen Anleitung](ANLEITUNG.md).

**So funktioniert es:** Der Controller (Docker, z. B. auf dem Align Controller) liefert nur die Oberfläche.
Die Ströme empfängt der **Helfer** auf deinem PC direkt von der Quelle; der Browser dekodiert auf der GPU.
Die **Browser-Erweiterung** startet den Helfer bei Bedarf von selbst.

> **Stand 0.2.1:** Für **Linux** gibt es ein fertiges Helfer-Paket. Für **macOS** und **Windows** wird der
> Helfer derzeit aus dem Quelltext gebaut (siehe [ausführliche Anleitung](ANLEITUNG.md#3-helfer-einrichten)).

## 1. Controller starten (einmal, Admin)

```bash
docker load -i stream-analyzer-0.2.1.app        # oder: docker pull ghcr.io/traxpoint/stream-analyzer:0.2.1
docker run -d --restart unless-stopped --name stream-analyzer -p 8443:8443 -v sa-data:/data stream-analyzer:0.2.1
```

`https://<controller>:8443` öffnen, Zertifikatswarnung bestätigen, mit **admin / password** anmelden und ein
eigenes Passwort vergeben. Unter **Quellen** die Ströme eintragen.

## 2. Helfer auf dem PC einrichten

| | Linux | macOS | Windows |
|---|---|---|---|
| Helfer holen | Paket aus den **Downloads** der Oberfläche entpacken: `tar xzf stream-analyzer-helper-0.2.1-linux-x86_64.tar.gz` | aus dem Quelltext bauen | aus dem Quelltext bauen |
| Für die Browser einrichten | `./install-browser.sh` | `./stream-analyzer native-install` | `stream-analyzer.exe native-install` |

Den Browser **vorher einmal gestartet** haben und **danach neu starten**.

## 3. Erweiterung installieren

Die ZIP-Dateien gibt es in den **Downloads** der Oberfläche.

| Browser | So geht's |
|---|---|
| **Chrome** | `…-chromium.zip` in einen festen Ordner entpacken → `chrome://extensions` → **Entwicklermodus** an → **Entpackte Erweiterung laden** → Ordner wählen |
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
