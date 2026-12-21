#!/bin/bash
# Baut das macOS-Installationspaket (.pkg) für die laufende Architektur (Apple Silicon: arm64).
# Voraussetzungen: Xcode Command Line Tools, Rust, Homebrew: ffmpeg pkg-config dylibbundler.
# Ergebnis: dist/stream-analyzer-<version>-macos-<arch>.pkg
#
# Installiert:
#   /usr/local/lib/stream-analyzer/stream-analyzer (+ libs/ mit FFmpeg und Abhängigkeiten)
#   /usr/local/bin/stream-analyzer → Verweis
#   /Library/Application Support/StreamAnalyzer/ (Erweiterung, Anleitungen, Deinstallation)
#   Native Messaging systemweit für Chrome, Edge, Chromium, Firefox
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
arch="$(uname -m)"
minos="$(sw_vers -productVersion | cut -d. -f1).0"
out="$root/dist"
work="$root/target/pkg"
rm -rf "$work"
mkdir -p "$out" "$work/root" "$work/scripts"

cargo build --release --locked

r="$work/root"
lib="$r/usr/local/lib/stream-analyzer"
share="$r/Library/Application Support/StreamAnalyzer"
mkdir -p "$lib/libs" "$r/usr/local/bin" "$share"
cp target/release/stream-analyzer "$lib/"
# FFmpeg und alle Homebrew-Abhängigkeiten mitnehmen, Pfade auf @executable_path/libs umbiegen
dylibbundler -of -cd -b -x "$lib/stream-analyzer" -d "$lib/libs" -p @executable_path/libs/ \
  -s "$(brew --prefix)/lib" </dev/null
# Nach install_name_tool sind die Signaturen ungültig: ad-hoc neu signieren (Pflicht auf Apple Silicon)
find "$lib/libs" -name '*.dylib' -exec codesign --force --sign - {} \;
codesign --force --sign - "$lib/stream-analyzer"
ln -s ../lib/stream-analyzer/stream-analyzer "$r/usr/local/bin/stream-analyzer"

exe=/usr/local/lib/stream-analyzer/stream-analyzer
nmh=de.traxpoint.streamanalyzer.json
for d in "Library/Google/Chrome/NativeMessagingHosts" \
         "Library/Microsoft/Edge/NativeMessagingHosts" \
         "Library/Application Support/Chromium/NativeMessagingHosts"; do
  mkdir -p "$r/$d"
  "$lib/stream-analyzer" native-manifest --path "$exe" > "$r/$d/$nmh"
done
mkdir -p "$r/Library/Application Support/Mozilla/NativeMessagingHosts"
"$lib/stream-analyzer" native-manifest --path "$exe" --firefox > "$r/Library/Application Support/Mozilla/NativeMessagingHosts/$nmh"

cp -R extension "$share/extension"
cp docs/ANLEITUNG.md docs/SCHNELLANLEITUNG.md LICENSE "$share/"
cp packaging/macos/uninstall.sh "$share/uninstall.sh"
chmod 755 "$share/uninstall.sh"

# Prüfen, dass das Programm mit den gebündelten Bibliotheken startet
"$lib/stream-analyzer" --version
otool -L "$lib/stream-analyzer" | grep -v -e '@executable_path' -e '/usr/lib/' -e '/System/' -e ':$' && {
  echo "FEHLER: nicht gebündelte Bibliothek" >&2; exit 1; } || true

pkgbuild --root "$r" --identifier de.traxpoint.streamanalyzer --version "$version" \
  --install-location / --ownership recommended "$work/component.pkg"

cat > "$work/distribution.xml" <<XML
<?xml version="1.0" encoding="utf-8"?>
<installer-gui-script minSpecVersion="2">
  <title>StreamAnalyzer $version</title>
  <options customize="never" require-scripts="false" hostArchitectures="$arch"/>
  <allowed-os-versions><os-version min="$minos"/></allowed-os-versions>
  <volume-check><allowed-os-versions><os-version min="$minos"/></allowed-os-versions></volume-check>
  <welcome file="welcome.txt" mime-type="text/plain"/>
  <license file="LICENSE" mime-type="text/plain"/>
  <choices-outline><line choice="default"><line choice="de.traxpoint.streamanalyzer"/></line></choices-outline>
  <choice id="default"/>
  <choice id="de.traxpoint.streamanalyzer" visible="false"><pkg-ref id="de.traxpoint.streamanalyzer"/></choice>
  <pkg-ref id="de.traxpoint.streamanalyzer" version="$version" onConclusion="none">component.pkg</pkg-ref>
</installer-gui-script>
XML
mkdir -p "$work/res"
cp LICENSE "$work/res/LICENSE"
cat > "$work/res/welcome.txt" <<TXT
StreamAnalyzer $version – Helfer für den Multiview-Player

Installiert das Programm stream-analyzer, die Anbindung an die Browser-Erweiterung
(Chrome, Edge, Chromium, Firefox) und die Erweiterung selbst unter
/Library/Application Support/StreamAnalyzer/extension.

Danach: Erweiterung im Browser laden und die Adresse des Controllers zulassen.
Anleitung: /Library/Application Support/StreamAnalyzer/ANLEITUNG.md
TXT
pkg="$out/stream-analyzer-$version-macos-$arch.pkg"
productbuild --distribution "$work/distribution.xml" --resources "$work/res" --package-path "$work" "$pkg"
# Optional signieren: SA_PKG_SIGN="Developer ID Installer: …"
if [ -n "${SA_PKG_SIGN:-}" ]; then
  productsign --sign "$SA_PKG_SIGN" "$pkg" "$pkg.signed" && mv "$pkg.signed" "$pkg"
fi
(cd "$out" && shasum -a 256 "$(basename "$pkg")" > "$(basename "$pkg").sha256")
echo "Fertig: $pkg"
