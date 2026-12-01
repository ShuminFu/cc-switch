# MO-02: the headless proxy (`cc-switch-cli proxy serve`) as a container.
#
#   docker build -f packaging/docker/Dockerfile -t cc-switch-proxy .
#   docker run -d --name cc-switch -p 15721:15721 \
#     -v "$HOME/.cc-switch:/data/.cc-switch" cc-switch-proxy
#
# The data dir (~/.cc-switch: database, settings) is the /data volume; the
# container runs as an unprivileged user (uid 10001), so the mounted folder
# must be writable by that uid. It listens on 0.0.0.0 inside the container,
# so every client outside it needs a client key (Settings → Routing →
# Remote access); /health is open for probes.
#
# The CLI binary links the Tauri library, so the runtime image carries the
# WebKitGTK shared libraries even though no window is ever opened.

ARG RUST_VERSION=1.95
FROM rust:${RUST_VERSION}-bookworm AS build
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      pkg-config libssl-dev libgtk-3-dev librsvg2-dev libdbus-1-dev \
      libwebkit2gtk-4.1-dev libsoup-3.0-dev \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY rust-toolchain.toml ./
COPY src-tauri ./src-tauri
# Tauri embeds ../dist at compile time; the CLI never serves it.
RUN mkdir -p dist \
 && cargo build --release --locked --manifest-path src-tauri/Cargo.toml --bin cc-switch-cli \
 && install -m 0755 src-tauri/target/release/cc-switch-cli /cc-switch-cli

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates libwebkit2gtk-4.1-0 libgtk-3-0 libdbus-1-3 libssl3 \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --user-group --home-dir /data --shell /usr/sbin/nologin ccswitch \
 && mkdir -p /data/.cc-switch \
 && chown -R 10001:10001 /data
COPY --from=build /cc-switch-cli /usr/local/bin/cc-switch-cli
ENV HOME=/data \
    CC_SWITCH_LOG=info
USER 10001:10001
WORKDIR /data
VOLUME ["/data"]
EXPOSE 15721
STOPSIGNAL SIGTERM
ENTRYPOINT ["cc-switch-cli", "proxy", "serve"]
CMD ["--listen", "0.0.0.0:15721"]
