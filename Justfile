set dotenv-load := true

# List available recipes
default:
    @just --list

# Install frontend dependencies (Bun only)
web-install:
    cd web && bun install

# Build embedded frontend into web/dist
build-web:
    cd web && bun install --frozen-lockfile || bun install
    cd web && bun run build

# Build full release binary with embedded webapp
build: build-web
    cargo build --release --bin zhermex

# Build debug binary (reuses existing web/dist)
build-debug:
    cargo build --bin zhermex

# Run backend API server in dev mode
dev-api:
    cargo run --bin zhermex -- serve

# Run frontend Vite dev server (proxies /api -> 127.0.0.1:8787)
dev-web:
    cd web && bun run dev

# Run backend + frontend together in dev mode
dev:
    #!/usr/bin/env bash
    set -euo pipefail
    trap 'kill 0' EXIT
    cargo run --bin zhermex -- serve &
    (cd web && bun run dev) &
    wait

# Run all Rust tests and frontend typecheck
test:
    cargo test --workspace
    cd web && bun run typecheck

# Check formatting, clippy and TS types
check:
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cd web && bun run typecheck

# Format Rust codebase
fmt:
    cargo fmt --all

# Clean build artifacts
clean:
    cargo clean
    rm -rf web/dist
