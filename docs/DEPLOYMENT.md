# Guide de Déploiement Zhermex

Sur chaque tag `v*`, `.github/workflows/release.yml` (appuyé sur les workflows réutilisables `zareix/gh-actions`) publie automatiquement :
1. **Les images conteneur multi-arch** (`linux/amd64`, `linux/arm64`) sur **GHCR** (`ghcr.io/zareix/zhermex`), en deux variantes : **lite** (tags `latest` / `vX.Y.Z`) et **full** (tags `full` / `vX.Y.Z-full`).
2. **Les binaires Rust autonomes** (`zhermex-linux-x86_64.tar.gz`, `zhermex-linux-aarch64.tar.gz`, `zhermex-macos-arm64.tar.gz` + `.sha256`) et les installateurs **Desktop** (macOS signé/notarisé, Windows, Linux) attachés à la **GitHub Release**.
3. **L'application iOS sur TestFlight** (`ios-testflight` sur `xcode-27` : archive Release + Cloud Signing via `mobile/ios/ExportOptions.plist` et les secrets App Store Connect `APPLE_API_KEY_*`, sans bloquer la GitHub Release).

---

## 1. Déploiement Docker / Compose (recommandé)

Un `Dockerfile` multi-stage (cibles `runner-lite` et `runner-full`, avec `uv` pré-installé pour `execute_code`) et un `compose.yaml` sont fournis à la racine du dépôt.

### Variantes d'image

| Variante | Tags | Contenu |
| --- | --- | --- |
| `lite` (défaut) | `latest`, `vX.Y.Z` | `debian:bookworm-slim` + outils de base, `mise` et `uv` — sans navigateur système |
| `full` | `full`, `vX.Y.Z-full` | `lite` + `chromium`, `xvfb`, `fonts-liberation`, `fonts-noto-color-emoji` (compatible `USER 1000:1000`) |

Les tags mobiles (`latest`, `full`) ne sont mis à jour que sur les releases stables (hors pré-release contenant `-`).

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
- **Sécurité** : le serveur tourne sous l'utilisateur non-root `zhermex` (UID/GID `1000`) avec `tini` comme init PID 1. L'entrypoint n'est root qu'éventuellement pour installer des paquets système (`ZHERMEX_APT_PACKAGES`), puis abandonne immédiatement les privilèges avant de lancer zhermex.
- **MCP externes (ex: DonSeTch / Bladebro)** :
  - Soit en mode HTTP Streamable (`donsetch mcp --http --port 8765`) dans un service sidecar Compose sur le même réseau Docker (`http://donsetch:8765/mcp`).
  - Soit en montant un binaire local en lecture seule dans `/usr/local/bin/`.
  - **Bladebro** nécessite la variante **full** (`ghcr.io/zareix/zhermex:full` / `:vX.Y.Z-full`), qui pré-installe `chromium`, `xvfb`, `fonts-liberation` et `fonts-noto-color-emoji` (compatible `USER 1000:1000` sans `user: "0:0"`, avec `CHROME_PATH=/usr/bin/chromium` si requis par la config MCP). Sur la variante `lite`, utiliser `:full` ou installer les paquets via `ZHERMEX_APT_PACKAGES`.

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

   Les outils `mise` sont persistés dans `MISE_DATA_DIR=/data/mise` (sur le volume `/data`). Au démarrage, l'entrypoint exécute `mise install --yes`, puis `mise upgrade --yes --prune` (met à jour les specs flottantes comme `latest` en remplaçant immédiatement l'ancienne version, avec repli silencieux si hors-ligne) et `mise prune --yes --tools` (supprime les versions qui ne sont plus déclarées).

3. **À chaud dans un conteneur en cours d'exécution** (immédiatement visible via les shims dans le `PATH`, sans redémarrer) :
   ```bash
   docker exec zhermex mise use -g node@22 bun@latest
   # ou pour des CLI Python via uv :
   docker exec zhermex uv tool install ruff
   ```

### Installer des paquets système Debian supplémentaires (`ZHERMEX_APT_PACKAGES`)

Les paquets nécessaires au navigateur système (`chromium`, `xvfb`, `fonts-liberation`, `fonts-noto-color-emoji`) sont **déjà pré-installés dans la variante `full`** — `bladebro` fonctionne donc directement sous `zhermex` (`1000:1000`) sans `user: "0:0"` ni `ZHERMEX_APT_PACKAGES`. Sur la variante `lite`, utiliser l'image `:full` ou déclarer ces paquets via la phase privilégiée ci-dessous.

Si un autre outil ou MCP réclame des paquets Debian supplémentaires (qui ne s'installent pas sans root), l'entrypoint propose une **phase privilégiée opt-in** :

1. démarrer le conteneur en root (`user: "0:0"`) ;
2. déclarer les paquets via `ZHERMEX_APT_PACKAGES` (espaces/virgules) ou `ZHERMEX_APT_PACKAGES_FILE` (un par ligne, `#` pour les commentaires) ;
3. l'entrypoint installe les paquets puis **abandonne immédiatement les privilèges** vers `zhermex` avant de lancer le serveur : le process zhermex ne tourne jamais en root.

```yaml
services:
  zhermex:
    image: ghcr.io/zareix/zhermex:latest
    user: "0:0"            # uniquement pour la phase d'installation (drop ensuite)
    environment:
      ZHERMEX_APT_PACKAGES: "ffmpeg poppler-utils"
```

Variante fichier (monté en lecture seule) :

```yaml
    environment:
      ZHERMEX_APT_PACKAGES_FILE: /data/apt-packages.txt
    volumes:
      - ./apt-packages.txt:/data/apt-packages.txt:ro
```

```text
# apt-packages.txt
ffmpeg
poppler-utils
```

> **Comportement** : l'installation n'est jouée qu'au démarrage du conteneur. Un marqueur dans la couche du conteneur évite de la rejouer sur un simple `restart` ; une recréation (mise à jour d'image) la rejoue automatiquement. Si le conteneur n'est pas lancé en root, la variable est ignorée avec un avertissement dans les logs. Pour des outils sans paquet système, préférer `mise` (non-root, ci-dessus — qui supporte nativement les backends `github:` pour les binaires natifs sans wrapper Node/bunx, et `npm:` pour les CLI/MCP JS).

> **Mémoire runtime** : le binaire `zhermex` embarque `mimalloc` compilé avec `no_thp` (désactive les Transparent Huge Pages 2 MiB sur Linux), purge immédiatement les pages libérées (`purge_delay = 0`, surchargeable via `MIMALLOC_PURGE_DELAY`), force un `mi_collect(true)` à chaque passe de maintenance (5 min) et plafonne le runtime Tokio à 4 worker threads par défaut (surchargeable via `ZHERMEX_WORKER_THREADS`). Le conteneur positionne en complément `MALLOC_ARENA_MAX=2` pour limiter la rétention mémoire glibc de SQLite et des sous-processus.

> **Alternative build-time** : pour figer des paquets supplémentaires dans une image, `dockerfile_inline` (Docker Compose v2.17+) reste possible :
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

## 4. Secrets, Backups & Maintenance SQLite

- **Secrets** : stocker les clés API (`OPENCODE_GO_API_KEY`, `OPENROUTER_API_KEY`, `BARK_WEBHOOK_URL`, etc.) uniquement en variables d'environnement (`.env` en mode `600`, `sops-nix`, ou secrets Docker) et les référencer dans les YAML via `${VAR_NAME}`.
- **Backups** : Zhermex sauvegarde automatiquement chaque ancienne version de `config.yaml` / `profile.yaml` dans `backups/`. Pour sauvegarder tout l'état (SQLite + mémoire + skills + config), sauvegarder le répertoire `$ZHERMEX_HOME` (ou utiliser `sqlite3 state.db ".backup ..."` à chaud grâce au mode WAL).
- **Rétention & compaction disque (`state.db`)** :
  - Désactivée par défaut (`storage.retention.enabled: false`). Une fois activée dans `config.yaml` (ou via `/settings/server` → *Storage & Retention*), la passe de maintenance (toutes les 5 min) purge les sessions archivées / inactives et/ou les `run_events` terminés au-delà des délais configurés, puis récupère les pages libres si `vacuum: true`.
  - Les nouvelles bases `state.db` sont créées avec `PRAGMA auto_vacuum = INCREMENTAL`. Les anciennes bases (`auto_vacuum = NONE`) sont migrées une seule fois à l'ouverture via un `VACUUM` one-shot (loggué `storage.vacuum.completed`, désactivable via `storage.auto_vacuum_migrate: false`).
  - **Effet de bord** : la suppression de sessions retire leurs messages de la recherche full-text (`session_search` / FTS5) et supprime leurs pièces jointes sur disque. En revanche, la purge `run_events_days` seule conserve `runs` et `tool_executions`, donc `/api/v1/stats` et la page Usage restent inchangés. Les runs actifs (`running`) ne sont jamais touchés.
  - **Observabilité** : `GET /api/v1/health/details` expose `storage.profile_db_bytes`, `storage.run_events_count`, `storage.freelist_pages` et `storage.free_bytes` (exploitables pour une alerte Gatus/monitoring).
  - **CLI manuelle** :
    ```bash
    zhermex maintenance --dry-run          # aperçu sans modification
    zhermex maintenance --apply            # applique la rétention configurée
    zhermex maintenance --vacuum           # récupère les pages libres (incremental_vacuum / VACUUM)
    zhermex maintenance --apply --vacuum --profile default
    ```
