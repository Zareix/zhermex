# Guide de Déploiement Zhermex

Zhermex est distribué sous deux formes construites automatiquement par GitHub Actions (`.github/workflows/release.yml`) :
1. **Image conteneur multi-arch** (`linux/amd64`, `linux/arm64`) publiée sur **GHCR** (`ghcr.io/zareix/zhermex`).
2. **Binaire autonome** (webapp React/Bun embarquée + SQLite WAL/FTS5 embarqué) publié dans les **GitHub Releases** (`zhermex-linux-x86_64.tar.gz`, `zhermex-macos-arm64.tar.gz` + `.sha256`).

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
- **Sécurité** : le conteneur tourne sous l'utilisateur non-root `zhermex` (UID/GID `1000`) avec `tini` comme init PID 1.
- **MCP externes (ex: DonSeTch / Bladebro)** :
  - Soit en mode HTTP Streamable (`donsetch mcp --http --port 8765`) dans un service sidecar Compose sur le même réseau Docker (`http://donsetch:8765/mcp`).
  - Soit en montant un binaire local en lecture seule dans `/usr/local/bin/`.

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
