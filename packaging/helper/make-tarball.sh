#!/bin/bash
# Baut das Helfer-Paket für Linux-PCs: Programm, mitgelieferte FFmpeg-Bibliotheken,
# Startskript und Desktop-Eintrag. Aufruf: make-tarball.sh <binary> <ausgabeordner>
set -euo pipefail
bin="$1"; out="$2"
version="$("$bin" --version | awk '{print $2}')"
name="stream-analyzer-helper-${version}-linux-x86_64"
work="$(mktemp -d)"; dir="$work/$name"
mkdir -p "$dir/lib" "$out"
cp "$bin" "$dir/stream-analyzer"
# Alle Bibliotheken außer der glibc-Familie mitnehmen
ldd "$bin" | awk '/=>/ {print $3}' | while read -r lib; do
  case "$(basename "$lib")" in
    libc.so*|libm.so*|libpthread.so*|libdl.so*|librt.so*|ld-linux*|libresolv.so*) ;;
    *) cp -L "$lib" "$dir/lib/" ;;
  esac
done
cp "$(dirname "$0")/start-helper.sh" "$(dirname "$0")/install-browser.sh" "$dir/"
cp "$(dirname "$0")/LIESMICH.txt" "$dir/"
cp "$(dirname "$0")/../../docs/SCHNELLANLEITUNG.md" "$(dirname "$0")/../../docs/ANLEITUNG.md" "$dir/"
cp "$(dirname "$0")/../../LICENSE" "$dir/" 2>/dev/null || true
chmod +x "$dir/start-helper.sh" "$dir/install-browser.sh" "$dir/stream-analyzer"
tar -C "$work" -czf "$out/$name.tar.gz" "$name"
(cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
rm -rf "$work"
echo "$out/$name.tar.gz"
