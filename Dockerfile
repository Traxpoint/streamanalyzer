# StreamAnalyzer – Controller-Image (z. B. für den NETGEAR Align Controller)
#
# Das Image liefert Oberfläche, Anmeldung, Quellen und Layouts. Mediendaten laufen NIE
# durch diesen Container: die Wiedergabe übernimmt der Helfer auf dem PC des Nutzers.
# Der Helfer für Linux-PCs wird mitgebaut und unter /downloads angeboten.

FROM ubuntu:24.04 AS build
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl build-essential pkg-config clang zip jq \
      libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev \
    && rm -rf /var/lib/apt/lists/*
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
ENV PATH=/root/.cargo/bin:$PATH
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY static static
RUN cargo build --release --locked
# Helfer-Paket für Linux-PCs: Programm + FFmpeg-Bibliotheken (unabhängig von der FFmpeg-Version des PCs)
COPY packaging/helper packaging/helper
COPY packaging/extension packaging/extension
COPY extension extension
COPY docs/SCHNELLANLEITUNG.md docs/ANLEITUNG.md docs/
RUN packaging/helper/make-tarball.sh target/release/stream-analyzer /out \
    && packaging/extension/build.sh /out

FROM ubuntu:24.04
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates libavcodec60 libavformat60 libavutil58 libswscale7 libswresample4 \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 streamanalyzer && useradd --system --uid 10001 --gid 10001 --home /data streamanalyzer \
    && mkdir -p /data /opt/stream-analyzer/downloads && chown 10001 /data
COPY --from=build /src/target/release/stream-analyzer /usr/local/bin/stream-analyzer
COPY --from=build /out/ /opt/stream-analyzer/downloads/
USER 10001
ENV DATA_DIR=/data LISTEN=0.0.0.0:8443 TLS_MODE=https
VOLUME /data
EXPOSE 8443
HEALTHCHECK --interval=30s --timeout=10s --start-period=10s --retries=3 CMD ["/usr/local/bin/stream-analyzer", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/stream-analyzer"]
CMD ["serve"]
