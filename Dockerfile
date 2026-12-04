# syntax=docker/dockerfile:1

# ---- Stage 1: build the SPA ----
FROM oven/bun:1.4.5 AS web-builder

WORKDIR /app

# Bun workspace: the lockfile lives at the repo root, so copy every member's
# manifest first for layer caching, then install from the workspace root.
COPY --link package.json bun.lock ./
COPY --link patches/ ./patches/
COPY --link web/package.json web/package.json
COPY --link desktop/package.json desktop/package.json
COPY --link mobile/package.json mobile/package.json
COPY --link wiki/package.json wiki/package.json
COPY --link mobile/Modules/Clipboard/package.json mobile/Modules/Clipboard/package.json
COPY --link mobile/Modules/DeepLink/package.json mobile/Modules/DeepLink/package.json
COPY --link mobile/Modules/HorizontalScroll/package.json mobile/Modules/HorizontalScroll/package.json
COPY --link mobile/Modules/Keychain/package.json mobile/Modules/Keychain/package.json
COPY --link mobile/Modules/SelectableText/package.json mobile/Modules/SelectableText/package.json
COPY --link mobile/Modules/ThinkingOrb/package.json mobile/Modules/ThinkingOrb/package.json
COPY --link mobile/Modules/BotAvatar/package.json mobile/Modules/BotAvatar/package.json

RUN --mount=type=cache,id=bun-cache,target=/root/.bun/install/cache \
    bun install --frozen-lockfile

COPY --link web/ ./web/
RUN cd web && bun run build


# ---- Stage 2: build the Rust binary (embeds the SPA) ----
FROM rust:bookworm AS rust-builder

WORKDIR /app

COPY --link Cargo.toml Cargo.lock ./
COPY --link crates/ ./crates/
COPY --link --from=web-builder /app/web/dist ./web/dist

RUN --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=cargo-target,target=/app/target \
    cargo build --release --bin zhermex && \
    cp /app/target/release/zhermex /usr/local/bin/zhermex


# ---- Stage 3: minimal runtime ----
FROM debian:bookworm-slim AS runner

RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates \
      curl \
      git \
      libatomic1 \
      python3 \
      tini \
      unzip \
      xz-utils \
    && rm -rf /var/lib/apt/lists/* \
    && curl -fsSL https://mise.run | MISE_INSTALL_PATH=/usr/local/bin/mise sh

COPY --link --from=ghcr.io/astral-sh/uv:latest /uv /uvx /usr/local/bin/
COPY --link --from=rust-builder /usr/local/bin/zhermex /usr/local/bin/zhermex
COPY --link --chmod=755 docker/entrypoint.sh /usr/local/bin/docker-entrypoint.sh

RUN groupadd --gid 1000 zhermex \
    && useradd --uid 1000 --gid 1000 --create-home --shell /bin/sh zhermex \
    && mkdir -p /data \
    && chown -R zhermex:zhermex /data

WORKDIR /data

ENV ZHERMEX_HOME=/data \
    ZHERMEX_BIND=0.0.0.0:8787 \
    ZHERMEX_LOG=zhermex=info \
    MISE_TRUSTED_CONFIG_PATHS=/data \
    MISE_YES=1 \
    PATH="/home/zhermex/.local/share/mise/shims:/home/zhermex/.local/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"

EXPOSE 8787
VOLUME ["/data"]

HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --retries=3 \
  CMD curl -fsS http://127.0.0.1:8787/api/v1/health >/dev/null || exit 1

USER 1000:1000

ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/docker-entrypoint.sh"]
CMD ["serve", "--bind", "0.0.0.0:8787"]
