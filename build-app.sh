#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# Erzeugt das Docker-Image und paketiert es als .app-Datei (wie bei AV Pilot).
#
# Die .app-Datei ist ein gzip-komprimierter Docker-Image-Tarball (`docker save`)
# für Docker-Hosts ohne Registry-Zugang: `docker load -i <datei>.app`.
#
# Der NETGEAR Align Controller nimmt diese Datei NICHT direkt an: Er installiert nur
# Pakete, die NETGEARs Align AppHub aus dem Registry-Image erzeugt (Erfahrung aus AV Pilot).
#
# Standard: Image aus dem Dockerfile (Build im Container). Mit --prebuilt wird das
# bereits gebaute target/release/stream-analyzer samt FFmpeg-Bibliotheken des Build-Systems
# verwendet (packaging/docker/Dockerfile.prebuilt, Build-System muss Ubuntu 24.04 sein).
# Nur zum Testen: Dieses FFmpeg bekommt keine Sicherheitsupdates von Debian.
# ---------------------------------------------------------------------------
set -euo pipefail
cd "$(dirname "$0")"

IMAGE="stream-analyzer"
VERSION=$(grep '^version' Cargo.toml | head -1 | cut -d'"' -f2)
APP_FILE="dist/${IMAGE}-${VERSION}.app"
ZIP_FILE="dist/${IMAGE}-${VERSION}-app.zip"
mkdir -p dist

if [ "${1:-}" = "--prebuilt" ]; then
  bin=target/release/stream-analyzer
  [ -x "$bin" ] || cargo build --release --locked
  root=packaging/docker/rootfs
  rm -rf "$root"
  mkdir -p "$root/usr/local/bin" "$root/opt/stream-analyzer/lib" "$root/opt/stream-analyzer/downloads"
  cp "$bin" "$root/usr/local/bin/"
  ldd "$bin" | awk '/=>/ {print $3}' | while read -r lib; do
    case "$(basename "$lib")" in
      libc.so*|libm.so*|libpthread.so*|libdl.so*|librt.so*|ld-linux*|libresolv.so*) ;;
      *) cp -L "$lib" "$root/opt/stream-analyzer/lib/" ;;
    esac
  done
  # Helfer-Pakete aus dist/deb/ (packaging/debian/build.sh dist/deb bzw. vom GitHub-Release)
  if ! cp dist/deb/*.deb "$root/opt/stream-analyzer/downloads/" 2>/dev/null; then
    echo "WARNUNG: keine .deb in dist/deb/ – das Image bietet keinen Helfer zum Download an" >&2
  fi
  packaging/extension/build.sh "$root/opt/stream-analyzer/downloads" >/dev/null
  echo "==> Baue Docker-Image ${IMAGE}:${VERSION} (vorgebaut) ..."
  docker build --platform linux/amd64 -f packaging/docker/Dockerfile.prebuilt \
    -t "${IMAGE}:${VERSION}" -t "${IMAGE}:latest" packaging/docker
  rm -rf "$root"
else
  echo "==> Baue Docker-Image ${IMAGE}:${VERSION} (linux/amd64) ..."
  # Laufzeit-Schicht immer neu: sonst bliebe ein altes FFmpeg aus dem Zwischenspeicher im Image
  docker build --pull --no-cache-filter runtime --platform linux/amd64 \
    -t "${IMAGE}:${VERSION}" -t "${IMAGE}:latest" .
fi

echo "==> Paketiere ${APP_FILE} ..."
docker save "${IMAGE}:${VERSION}" "${IMAGE}:latest" | gzip -9 > "${APP_FILE}"
docker image inspect "${IMAGE}:${VERSION}" --format '{{.Id}}' > "dist/${IMAGE}-${VERSION}-image.txt"

cat > dist/HINWEIS-ALIGN-CONTROLLER.txt <<'TXT'
StreamAnalyzer – Hinweis zum NETGEAR Align Controller / Note on the NETGEAR Align Controller

DE: Der Align Controller installiert Apps nur über den NETGEAR Align AppHub. Diese .app ist
    ein Docker-Image (docker save, gzip) – auf Docker-Hosts:
      docker load -i stream-analyzer-<version>.app
      docker run -d --name stream-analyzer -p 8443:8443 -v sa-data:/data stream-analyzer:<version>
    Anmeldung: admin / password (Wechsel wird erzwungen). Mediendaten laufen nie über den Controller:
    die Wiedergabe übernimmt auf dem PC des Nutzers der Helfer (Debian/Ubuntu, Download in der Oberfläche) oder VLC.

EN: The Align Controller installs apps only through the NETGEAR Align AppHub. This .app is a
    Docker image (docker save, gzip) for Docker hosts: docker load -i stream-analyzer-<version>.app
TXT
rm -f "${ZIP_FILE}"
(cd dist && zip -q "$(basename "${ZIP_FILE}")" "$(basename "${APP_FILE}")" HINWEIS-ALIGN-CONTROLLER.txt \
  && sha256sum "$(basename "${APP_FILE}")" "$(basename "${ZIP_FILE}")" > SHA256SUMS)

echo ""
echo "Fertig: ${APP_FILE} ($(du -h "${APP_FILE}" | cut -f1))"
echo "Release-Assets: ${ZIP_FILE}, dist/SHA256SUMS"
