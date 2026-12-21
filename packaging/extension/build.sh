#!/bin/bash
# Packt die Browser-Erweiterung. Aufruf: build.sh <ausgabeordner>
#   stream-analyzer-extension-<v>-chromium.zip  Chrome/Edge/Chromium (mit "key" → feste ID,
#                                              passend zum Native-Host; entpackt laden)
#   stream-analyzer-extension-<v>-firefox.zip   Firefox (ohne "key"; zum Signieren bei AMO,
#                                              auch für den Chrome Web Store geeignet)
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
out="$(mkdir -p "$1" && cd "$1" && pwd)"
src="$root/extension"
version="$(jq -r .version "$src/manifest.json")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp -r "$src" "$work/chromium"
cp -r "$src" "$work/firefox"
jq 'del(.key) | del(.background.service_worker)' "$src/manifest.json" > "$work/firefox/manifest.json"
for v in chromium firefox; do
  f="$out/stream-analyzer-extension-${version}-${v}.zip"
  rm -f "$f"
  (cd "$work/$v" && zip -qrX "$f" . -x '.*')
  (cd "$out" && sha256sum "$(basename "$f")" > "$(basename "$f").sha256")
  echo "$f"
done
