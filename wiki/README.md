# Zhermex Wiki

Documentation site for **Zhermex**, built with [Fumadocs](https://fumadocs.dev) (`@fumadocs/base-ui`), Next.js static export, Orama static search, bilingual i18n (`en` / `fr`), and auto-generated OpenAPI 3.1 API Reference (`fumadocs-openapi`).

## Development

```bash
# Regenerate openapi.json from zhermex-server (from repo root)
just openapi

# Install dependencies & start dev server
bun install
bun run dev
```

Visit `http://localhost:3000/zhermex/en`.

## Build & Checks

```bash
bun run types:check
bun run lint
bun run format:check
bun run build        # static export into ./out
```
