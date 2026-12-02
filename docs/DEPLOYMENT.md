# Guide de Déploiement Zhermex

Sur chaque tag `v*`, `.github/workflows/release.yml` (appuyé sur les workflows réutilisables `zareix/gh-actions`) publie automatiquement :
1. **L'image conteneur multi-arch** (`linux/amd64`, `linux/arm64`) sur **GHCR** (`ghcr.io/zareix/zhermex`).
2. **Les binaires Rust autonomes** (`zhermex-linux-x86_64.tar.gz`, `zhermex-linux-aarch64.tar.gz`, `zhermex-macos-arm64.tar.gz` + `.sha256`) attachés à la **GitHub Release**.

---

## 1. Déploiement Docker / Compose (recommandé)

Un `Dockerfile` multi-stage (avec `uv` pré-installé pour `execute_code`) et un `compose.yaml` sont fournis à la racine du dépôt.

### Démarrage rapide

```bash
# 1. Créer un fichier .env (mode 600, jamais commité)
cat <<'EOF' > .env
OPENCODE_GO_API_KEY=sk-...
BARK_WEBHOOK_URL=https://api.day.app/...
# Optionnel : création auto du 1er admin si global.db est vide
# ZHERMEX_ADMIN_USER=admin
# ZHERMEX_ADMIN_PASSWORD=changeme-strong-password
EOF
chmod 600 .env

# 2. Lancer avec Docker Compose (pull GHCR ou build local)
docker compose up -d
```

### Points clés conteneur
- **Persistance** : monter un volume persistant sur `/data` (`ZHERMEX_HOME=/data`) contenant `config.yaml`, `global.db`, `backups/` et `profiles/<slug>/`.
- **Healthcheck intégré** : `GET http://127.0.0.1:8787/api/v1/health`.
- **Logs structurés JSON** : définir `ZHERMEX_LOG_FORMAT=json` (ou `--log-format json`, ou `server.log_format: json` dans `config.yaml`) pour émettre des logs NDJSON prêts pour Loki/Vector/Datadog.
- **Sécurité** : le conteneur tourne sous l'utilisateur non-root `zhermex` (UID/GID `1000`) avec `tini` comme init PID 1.
- **MCP externes (ex: DonSeTch / Bladebro)** :
  - Soit en mode HTTP Streamable (`donsetch mcp --http --port 8765`) dans un service sidecar Compose sur le même réseau Docker (`http://donsetch:8765/mcp`).
  - Soit en montant un binaire local en lecture seule dans `/usr/local/bin/`.

### Installer des runtimes & outils supplémentaires (`mise.toml` / `ZHERMEX_TOOLS`)

L'image embarque [`mise`](https://mise.jdx.dev) (**100 % non-root**, sans rebuild d'image). Les outils et caches restent dans `/home/zhermex/.local` (hors `/data` pour garder les backups propres) et sont réinstallés automatiquement au démarrage lors d'une recréation de conteneur.

Trois façons cumulables d'ajouter des outils (ex: `bun`, `node@22`, `jq`, `ripgrep`, `gh`, packages `npm:` / `pipx:` / `aqua:`…) :

1. **Via un fichier `mise.toml` monté (recommandé, déclaratif et versionné)** :
   ```toml
   # mise.toml
   [tools]
   bun = "latest"
   node = "22"
   jq = "latest"
   "npm:@modelcontextprotocol/server-filesystem" = "latest"

   [env]
   NODE_ENV = "production"
   ```
   Puis dans `compose.yaml` :
   ```yaml
   volumes:
     - zhermex_data:/data
     - ./mise.toml:/data/mise.toml:ro
   ```
   *(Chemin personnalisable via `ZHERMEX_MISE_CONFIG` si le fichier est monté ailleurs.)*

2. **Via la variable d'environnement `ZHERMEX_TOOLS`** (sans fichier dédié, séparés par espaces ou virgules) :
   ```yaml
   environment:
     ZHERMEX_TOOLS: "bun@latest node@22 jq"
   ```

3. **À chaud dans un conteneur en cours d'exécution** (immédiatement visible via les shims dans le `PATH`, sans redémarrer) :
   ```bash
   docker exec zhermex mise use -g node@22 bun@latest
   # ou pour des CLI Python via uv :
   docker exec zhermex uv tool install ruff
   ```

> **Besoin de paquets système Debian (`apt`, ex: `ffmpeg`, `tesseract-ocr`) ?**
> Étendez l'image directement dans `compose.yaml` avec `dockerfile_inline` (Docker Compose v2.17+) tout en restant non-root au runtime :
> ```yaml
> services:
>   zhermex:
>     build:
>       dockerfile_inline: |
>         FROM ghcr.io/zareix/zhermex:latest
>         USER root
>         RUN apt-get update && apt-get install -y --no-install-recommends ffmpeg \
>             && rm -rf /var/lib/apt/lists/*
>         USER 1000:1000
> ```

---

## 2. Déploiement en binaire autonome

### Depuis les GitHub Releases

```bash
curl -fsSLO https://github.com/Zareix/zhermex/releases/latest/download/zhermex-linux-x86_64.tar.gz
curl -fsSLO https://github.com/Zareix/zhermex/releases/latest/download/zhermex-linux-x86_64.tar.gz.sha256
sha256sum -c zhermex-linux-x86_64.tar.gz.sha256
tar -xzf zhermex-linux-x86_64.tar.gz
sudo install -m 0755 zhermex /usr/local/bin/zhermex
```

### Build local depuis les sources

```bash
just build
./target/release/zhermex --home ~/.zhermex serve --bind 0.0.0.0:8787
```

---

## 3. Reverse Proxy & Tailscale (SSE-safe)

> **Important pour le streaming SSE (`/api/v1/sessions/{id}/stream`)** : tout reverse proxy devant Zhermex doit désactiver le buffering de réponse pour que les deltas de texte/thinking arrivent en temps réel.

### Tailscale Serve (le plus simple & sécurisé pour accès iOS/desktop)

```bash
tailscale serve --bg http://127.0.0.1:8787
```

Active `server.cookie_secure: true` dans `config.yaml` une fois derrière HTTPS.

### Caddy

```caddyfile
zhermex.example.com {
    reverse_proxy 127.0.0.1:8787 {
        flush_interval -1
    }
}
```

### Nginx

```nginx
location / {
    proxy_pass http://127.0.0.1:8787;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_set_header Connection "";
    proxy_buffering off;
    proxy_cache off;
    proxy_read_timeout 3600s;
}
```

---

## 4. Secrets & Backups

- **Secrets** : stocker les clés API (`OPENCODE_GO_API_KEY`, `OPENROUTER_API_KEY`, `BARK_WEBHOOK_URL`, etc.) uniquement en variables d'environnement (`.env` en mode `600`, `sops-nix`, ou secrets Docker) et les référencer dans les YAML via `${VAR_NAME}`.
- **Backups** : Zhermex sauvegarde automatiquement chaque ancienne version de `config.yaml` / `profile.yaml` dans `backups/`. Pour sauvegarder tout l'état (SQLite + mémoire + skills + config), sauvegarder le répertoire `$ZHERMEX_HOME` (ou utiliser `sqlite3 state.db ".backup ..."` à chaud grâce au mode WAL).
