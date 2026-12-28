# StreamAnalyzer – Controller-Image (z. B. für den NETGEAR Align Controller)
#
# Das Image liefert Oberfläche, Anmeldung, Quellen und Layouts. Mediendaten laufen NIE
# durch diesen Container: die Wiedergabe übernimmt der Helfer (Debian/Ubuntu) oder VLC auf dem PC des Nutzers.
# Die Helfer-Pakete für Debian 13 und Ubuntu 24.04 werden mitgebaut und unter /downloads angeboten.

FROM ubuntu:24.04 AS ubuntu
ENV DEBIAN_FRONTEND=noninteractive PATH=/root/.cargo/bin:/usr/sbin:/usr/bin:/sbin:/bin
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates build-essential devscripts debhelper rustup clang libclang-dev pkgconf zip jq \
      libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev \
    && rm -rf /var/lib/apt/lists/* && rustup default stable
WORKDIR /build/src
COPY . .
RUN packaging/debian/build.sh /out && packaging/extension/build.sh /out

FROM debian:trixie AS debian
ENV DEBIAN_FRONTEND=noninteractive PATH=/root/.cargo/bin:/usr/sbin:/usr/bin:/sbin:/bin
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates build-essential devscripts debhelper rustup clang libclang-dev pkgconf \
      libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev \
    && rm -rf /var/lib/apt/lists/* && rustup default stable
WORKDIR /build/src
COPY . .
RUN packaging/debian/build.sh /out && dpkg-deb -x /out/stream-analyzer_*_amd64.deb /pkg

# Debian als Laufzeit: Sicherheitsupdates für FFmpeg gibt es dort frei, bei Ubuntu 24.04 nur mit Ubuntu Pro
FROM debian:trixie-slim AS runtime
# upgrade: Das Basis-Image kann älter sein als die letzten Sicherheitsupdates. Beim Neubau auf demselben Rechner
# braucht es --no-cache-filter runtime, sonst nimmt Docker diese Schicht samt altem FFmpeg aus dem Zwischenspeicher.
RUN apt-get update && apt-get upgrade -y && apt-get install -y --no-install-recommends \
      ca-certificates libavcodec61 libavformat61 libavutil59 libswscale8 libswresample5 \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 streamanalyzer && useradd --system --uid 10001 --gid 10001 --home /data streamanalyzer \
    && mkdir -p /data /opt/stream-analyzer/downloads && chown 10001 /data
COPY --from=debian /pkg/usr/bin/stream-analyzer /usr/local/bin/stream-analyzer
COPY --from=ubuntu /out/ /opt/stream-analyzer/downloads/
COPY --from=debian /out/ /opt/stream-analyzer/downloads/
LABEL org.opencontainers.image.source="https://github.com/Traxpoint/streamanalyzer" \
      org.opencontainers.image.licenses="GPL-3.0-or-later"
USER 10001
# TLS_MODE hier nicht setzen: Der Standard hängt davon ab, ob das Image als App auf dem Align Controller läuft
ENV DATA_DIR=/data LISTEN=0.0.0.0:8443
VOLUME /data
EXPOSE 8443
HEALTHCHECK --interval=30s --timeout=10s --start-period=10s --retries=3 CMD ["/usr/local/bin/stream-analyzer", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/stream-analyzer"]
CMD ["serve"]
