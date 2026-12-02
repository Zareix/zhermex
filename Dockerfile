# syntax=docker/dockerfile:1.7

# Stage 1: Build embedded frontend (Bun + Vite + React 19)
FROM oven/bun:1-alpine AS web-builder
WORKDIR /src/web
COPY web/package.json web/bun.lock ./
RUN bun install --frozen-lockfile
COPY web/ ./
RUN bun run build

# Stage 2: Build standalone Rust binary with embedded web/dist
FROM rust:bookworm AS rust-builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
COPY --from=web-builder /src/web/dist web/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --bin zhermex && \
    cp /src/target/release/zhermex /usr/local/bin/zhermex

# Stage 3: Minimal runtime image with uv (for execute_code) & git/curl
FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates \
      curl \
      git \
      python3 \
      tini \
    && rm -rf /var/lib/apt/lists/*

COPY --from=ghcr.io/astral-sh/uv:latest /uv /uvx /usr/local/bin/
COPY --from=rust-builder /usr/local/bin/zhermex /usr/local/bin/zhermex

RUN groupadd --gid 1000 zhermex \
    && useradd --uid 1000 --gid 1000 --create-home --shell /bin/sh zhermex \
    && mkdir -p /data \
    && chown -R zhermex:zhermex /data

USER zhermex
WORKDIR /data

ENV ZHERMEX_HOME=/data \
    ZHERMEX_BIND=0.0.0.0:8787 \
    ZHERMEX_LOG=zhermex=info

EXPOSE 8787
VOLUME ["/data"]

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD curl -fsS http://127.0.0.1:8787/api/v1/health >/dev/null || exit 1

ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/zhermex"]
CMD ["serve", "--bind", "0.0.0.0:8787"]
