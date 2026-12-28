# StreamAnalyzer

**[Deutsch](README.md) | [English](README.en.md)**

**Multiview player and stream analysis for AV-over-IP and broadcast – Rust + FFmpeg, GPL-3.0.**

StreamAnalyzer shows up to **6 streams at once in the browser**, each with its own controls and volume,
and **continuously checks the streams for faults** (dropouts, corrupt packets, continuity counter and PCR
errors, black, freeze, silence, clipping). Findings are logged on the user's PC and centrally on the controller.

The application is started from the **NETGEAR Align Controller** (or any other server). **Media never
passes through the controller**: it goes directly from the source to the user's PC and is decoded there –
in the browser on the **GPU** (WebCodecs) where available.

![Four windows with analysis log](docs/bilder/controller.png)

**Guides (German):** [Quick start](docs/SCHNELLANLEITUNG.md) · [Full guide](docs/ANLEITUNG.md) · In the app: **F1**

## How it works

* **Controller** (`stream-analyzer serve`, container image): web UI, mandatory sign-in, source list (admins),
  layout per user, central event log, helper download. There is deliberately no endpoint that opens a source
  or relays data.
* **Helper** (`stream-analyzer helper`) on the user's PC: listens on `127.0.0.1` only, receives the source
  directly with FFmpeg and passes the **compressed** packets to the browser, which decodes them with WebCodecs
  (hardware preferred). For codecs the browser cannot decode (MPEG-2, MP2, AC-3, …) the helper decodes
  locally with FFmpeg – with VAAPI/CUDA where possible – and sends pictures or PCM.

| | Browser GPU (WebCodecs) | Helper (FFmpeg) |
|---|---|---|
| Video | H.264, HEVC, AV1, VP9, VP8 | MPEG-2, MPEG-4, JPEG 2000, ProRes, … |
| Audio | AAC, Opus, MP3, FLAC | MP2, AC-3, E-AC-3, PCM, … |
| Transport | – | SRT, RTP, UDP/multicast, RTSP, HLS, MPEG-TS files |

## Stream analysis

Stall (> 2 s without data), corrupt packets, timestamp jumps, decode errors, black (≥ 2 s), freeze (≥ 3 s),
silence (≥ 5 s below −60 dBFS), clipping, bitrate drop, resolution change, reconnects – plus, if
[TSDuck](https://tsduck.io) is installed, continuity counter and PCR jitter checks for UDP/RTP.
Command line: `probe`, `analyze`, `ts-check` (own TR 101 290 priority 1/2 checker).

Log: one JSON line per event – helper `~/.config/stream-analyzer/logs/`, controller `<DATA_DIR>/events/`.
In the UI: **Log** → filter, load saved, export CSV.

## Quick start

```bash
# Controller
docker run -d --restart unless-stopped --name stream-analyzer -p 8443:8443 -v sa-data:/data \
  ghcr.io/traxpoint/stream-analyzer:latest
# Helper on the user's PC (Debian 13 / Ubuntu 24.04, download offered by the controller UI)
sudo apt install ./stream-analyzer_*_amd64.deb
stream-analyzer helper --allow-origin https://<controller>:8443
```

Sign in with `admin` / `password` and set your own password. Without `--allow-origin` the UI offers
**“Allow this controller in the helper”**. Settings and security details: see the German [README](README.md).

### Security updates for the image

Every week the latest release is rebuilt with Debian's current security updates (FFmpeg above all) and published under
the same version number. A running container only gets them once you pull and recreate it; the `sa-data` volume stays:

```bash
docker pull ghcr.io/traxpoint/stream-analyzer:latest
docker rm -f stream-analyzer             # then repeat the docker run command from above
```

### Build the image yourself

You need Docker (with BuildKit), Git, an amd64 machine and internet access:

```bash
git clone https://github.com/Traxpoint/streamanalyzer
cd streamanalyzer
git checkout v0.3.5                      # the release you want; omit for the current state
docker build --pull --no-cache-filter runtime -t stream-analyzer:0.3.5 .
```

The `Dockerfile` fetches Rust and the FFmpeg libraries and also builds both helper packages (`.deb`). FFmpeg in
the image is the Debian 13 package; running the same command again picks up the latest security updates. Package and
compiler versions are not pinned, so the result is not bit-identical to the published image.

### Other systems: VLC

Helper packages exist for Debian 13 and Ubuntu 24.04 only. On Windows, macOS and other Linux distributions install
[VLC](https://www.videolan.org/vlc/): ▶ on the controller page downloads a small `.xspf` file that opens the source
directly in VLC (UDP/multicast, RTP, SRT, RTSP, HLS). Analysis, log and the multiview grid need the helper. The VLC from
the Debian/Ubuntu repositories has no RTSP support; SRT with `mode=listener` needs VLC 3.0.24.

### Firefox extension

The extension starts and stops the helper via **native messaging** and manages allowed controllers; the
controller page then starts the helper by itself. It does not receive streams (browsers do not let extensions
open UDP/SRT/RTSP or run FFmpeg), so the helper is still needed. The Debian/Ubuntu package sets up native messaging;
install the signed extension (`streamanalyzer@traxpoint.de`) and allow the controller address in its popup.

Without the extension, **Start helper** on the controller page starts the installed helper through the `streamanalyzer:`
address (the browser asks once). If the helper is missing, the page shows the package and the install command.

## License

GPL-3.0-or-later ([LICENSE](LICENSE)). FFmpeg (LGPL/GPL) is linked dynamically via ffmpeg-next (WTFPL);
TSDuck (BSD-2-Clause) runs as an optional separate process.

## Help and contact

Questions, bugs and requests: <https://github.com/Traxpoint/streamanalyzer>
