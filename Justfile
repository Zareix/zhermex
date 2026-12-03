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
    cd web && bun run format:check
    cd web && bun run lint
    cd web && bun run typecheck

# Format Rust and frontend code
fmt:
    cargo fmt --all
    cd web && bun run format

# Clean build artifacts
clean:
    cargo clean
    rm -rf web/dist

# Install mobile (NitroUI) dependencies
mobile-install:
    cd mobile && (bun install --frozen-lockfile || bun install)

# Prepare mobile native projects & Nitro bindings
mobile-prepare:
    cd mobile && bun run nitro-ui prepare

# Start NitroUI mobile dev server (Fast Refresh)
mobile-start:
    cd mobile && bun run start

# Typecheck mobile (NitroUI) TypeScript
mobile-typecheck:
    cd mobile && bun run typecheck

# Build mobile iOS app for simulator (build-only)
mobile-ios-build:
    cd mobile && bun run ios --build-only

# Build mobile iOS app in Release mode (Static Hermes, build-only)
mobile-ios-release:
    cd mobile && bun run ios --build-only --release

# Install desktop (Electron) client dependencies
desktop-install:
    cd desktop && bun install

# Run the Electron desktop client (rebuilds web/dist first)
desktop: build-web
    cd desktop && bun install && bunx electron .

# Export OpenAPI 3.1 JSON specification for the wiki
openapi:
    cargo run --bin zhermex -- openapi -o wiki/openapi.json

# Install wiki (Fumadocs) dependencies
wiki-install:
    cd wiki && (bun install --frozen-lockfile || bun install)

# Run Fumadocs wiki dev server (http://localhost:3000/zhermex/en)
wiki-dev:
    cd wiki && bun run dev

# Build static Fumadocs wiki into wiki/out
wiki-build:
    cd wiki && (bun install --frozen-lockfile || bun install)
    cd wiki && bun run build

# Check wiki types, lint, and formatting
wiki-check:
    cd wiki && bun run types:check
    cd wiki && bun run lint
    cd wiki && bun run format:check
