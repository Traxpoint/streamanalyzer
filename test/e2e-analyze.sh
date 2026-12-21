#!/bin/bash
# Ende-zu-Ende-Test der Analyse: erzeugt einen Transportstrom, entfernt Pakete (CC-Fehler)
# und prüft, dass FFmpeg-Analyse und eingebauter TR-101-290-Prüfer sie finden.
set -euo pipefail
bin="$(realpath "$1")"
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
cd "$work"
ffmpeg -loglevel error -y -f lavfi -i testsrc2=size=640x360:rate=25 -f lavfi -i sine=frequency=1000:sample_rate=48000 \
  -t 4 -c:v libx264 -preset ultrafast -g 25 -c:a aac -f mpegts ok.ts
python3 - <<'PY'
d = open("ok.ts", "rb").read()
p = [d[i:i + 188] for i in range(0, len(d), 188)]
open("bad.ts", "wb").write(b"".join(x for i, x in enumerate(p) if i not in (300, 301, 700)))
PY
"$bin" ts-check ok.ts > ok.json
"$bin" ts-check bad.ts > bad.json
python3 - <<'PY'
import json
ok = json.load(open("ok.json")); bad = json.load(open("bad.json"))
assert ok["priority1_errors"] == 0, ok["errors"]
assert bad["errors"]["continuity_count_error"] >= 2, bad["errors"]
print("ts-check ok:", bad["errors"]["continuity_count_error"], "CC-Fehler gefunden")
PY
SA_TSDUCK=off "$bin" analyze bad.ts --seconds 8 > report.json
python3 - <<'PY'
import json
r = json.load(open("report.json"))
codes = {a.get("code") for a in r["alerts"]}
assert r["source"]["video"]["webcodec"].startswith("avc1."), r["source"]
assert "corrupt" in codes, codes
print("analyze ok:", sorted(c for c in codes if c))
PY
