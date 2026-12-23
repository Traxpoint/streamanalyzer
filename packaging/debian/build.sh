#!/bin/bash
# Baut das .deb für die laufende Distribution (Debian 13 oder Ubuntu 24.04) im aktuellen Quellbaum.
# Aufruf: build.sh <ausgabeordner>
# Je Distribution eine eigene Paketversion, weil sich die FFmpeg-Bibliotheken unterscheiden.
set -euo pipefail
out="$(mkdir -p "$1" && cd "$1" && pwd)"
cd "$(dirname "$0")/../.."
. /etc/os-release
case "$ID$VERSION_ID" in
  debian13) suffix=deb13 ;;
  ubuntu24.04) suffix=ubuntu24.04 ;;
  *) echo "Nur Debian 13 und Ubuntu 24.04 (hier: $PRETTY_NAME)" >&2; exit 1 ;;
esac
keep="$(mktemp)"
cp debian/changelog "$keep"
trap 'cat "$keep" > debian/changelog; rm -f "$keep"' EXIT
v="$(dpkg-parsechangelog -S Version)"
DEBFULLNAME=Traxpoint DEBEMAIL=6563734+Traxpoint@users.noreply.github.com \
  dch -b -v "$v+$suffix" -D "$VERSION_CODENAME" "Build for $PRETTY_NAME."
dpkg-buildpackage -us -uc -b
deb="stream-analyzer_$v+${suffix}_$(dpkg --print-architecture).deb"
mv "../$deb" "$out/"
rm -f "../stream-analyzer-dbgsym_$v+$suffix"_*.*deb "../stream-analyzer_$v+$suffix"_*.{buildinfo,changes}
(cd "$out" && sha256sum "$deb" > "$deb.sha256")
echo "$out/$deb"
