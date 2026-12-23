#!/bin/bash
# Packt die Firefox-Erweiterung. Aufruf: build.sh <ausgabeordner>
#   stream-analyzer-extension-<v>-firefox.zip   zum Signieren bei Mozilla (AMO)
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
out="$(mkdir -p "$1" && cd "$1" && pwd)"
version="$(jq -r .version "$root/extension/manifest.json")"
f="$out/stream-analyzer-extension-${version}-firefox.zip"
rm -f "$f"
(cd "$root/extension" && zip -qrX "$f" . -x '.*')
(cd "$out" && sha256sum "$(basename "$f")" > "$(basename "$f").sha256")
echo "$f"
