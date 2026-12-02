# Zhermex

Lightweight, modular, async-first personal AI agent written in **Rust** with an embedded **Bun + React + TanStack** webapp — inspired by Nous Research's Hermes Agent.

## Highlights
- **Single autonomous binary** with embedded webapp (`rust-embed`) and embedded SQLite (`WAL` + `FTS5`).
- **Disconnected async execution & resumable SSE streaming** (close the tab or lose network mid-run, reconnect without losing tokens or tool outputs).
- **Modular traits & YAML config** (OpenAI-compatible providers, MCP servers, Markdown memory, `agentskills.io` skills, Bark/webhook notifications).
- **User/password auth & isolated per-user profiles** (separate workspace, env, `SOUL.md`, `MEMORY.md`, `USER.md`, skills, SQLite history, and crons).
- **Prompt & Script crons** with preflight checks and webhook notifications.

## Documentation
- [docs/README.md](./docs/README.md) — Documentation index
- [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md) — Full technical specification
- [docs/ROADMAP.md](./docs/ROADMAP.md) — Phased implementation roadmap

## Quickstart

### Prerequisites
- **macOS / Linux**: Rust toolchain, `bun`, `just`
- **NixOS**: run `nix develop` (or enable `direnv` via `.envrc`)

### Commands
```bash
# Run API + Vite HMR webapp together
just dev

# Build embedded webapp + release binary
just build

# Run tests and typechecks
just test

# Run formatting, clippy, and typechecks
just check
```

### CLI
```bash
zhermex init
zhermex serve --bind 127.0.0.1:8787
zhermex user create raphael --password "change-me" --admin
zhermex profile list
```
