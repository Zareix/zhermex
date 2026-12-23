# Configuration Zhermex (`config.yaml` & `profile.yaml`)

Zhermex sépare la configuration en deux niveaux :
- **`$ZHERMEX_HOME/config.yaml`** : serveur HTTP, providers LLM partagés, notifiers (iOS APNs natif & webhooks Bark/ntfy), intégrations globales (`integrations.t3_code`, `integrations.github`).
- **`$ZHERMEX_HOME/profiles/<slug>/profile.yaml`** : overrides propres au profil (modèle, modèle vision, budgets de contexte, variables d'env, outils, serveurs MCP, orchestration `code`, notifications).

## Variables d'environnement & Secrets

- `ZHERMEX_HOME` : dossier racine (défaut `~/.zhermex`).
- `ZHERMEX_BIND` : override `host:port` (ex: `0.0.0.0:8787`).
- `ZHERMEX_PUBLIC_URL` : URL externe de l'instance (ex: `https://zhermex.example.com`), utilisée en fallback de `server.public_url` pour générer les liens cliquables des notifications en mode `link_mode: web`.
- `ZHERMEX_LOG` : filtre `tracing` (ex: `zhermex=info`).
- `ZHERMEX_LOG_FORMAT` : format de sortie des logs (`compact` par défaut, ou `json` pour des logs structurés NDJSON ; également configurable via `--log-format` ou `server.log_format` dans `config.yaml`).
- `OTEL_EXPORTER_OTLP_ENDPOINT` / `OTEL_EXPORTER_OTLP_AUTH` / `OTEL_SERVICE_NAME` : utilisables via interpolation `${...}` (ou en fallback direct pour l'endpoint/service) lorsque `observability.otlp.enabled: true`.
- `ZHERMEX_ADMIN_USER` / `ZHERMEX_ADMIN_PASSWORD` : création automatique du premier compte admin si `global.db` est vide.
- `ZHERMEX_SECRETS_KEY` : clé maître pour le coffre chiffré AES-256-GCM intégré (`tools.secrets.provider: builtin`), utilisée en fallback de `tools.secrets.key`.
- **Interpolation `${VAR_NAME}` & `${SECRET:name}`** : `${VAR_NAME}` est résolue depuis l'environnement au runtime (ex : `${T3CODE_TOKEN}`, `${GITHUB_TOKEN}`) ; `${SECRET:name}` est résolue depuis le `SecretProvider` du profil (`builtin` ou `openbao`) dans `profile.env`, `mcp_servers` (`url`, `headers`, `env`), `tools.web_fetch`, `tools.web_search`, `crons`, `integrations` (`integrations.t3_code.token`, `integrations.github.token`), ainsi que les `providers` et `notifiers` utilisés par le profil. Ne jamais écrire de secret en clair dans le YAML ; `config_read` masque automatiquement les secrets littéraux tout en préservant les références `${VAR_NAME}` et `${SECRET:name}`.
- **Variable spéciale `${SESSION_ID}`** : disponible dans `providers.<name>.default_headers` (injectée aussi automatiquement en `x-opencode-session` pour les endpoints `opencode.ai`).

## Exemple `config.yaml` (avec OpenCode Go + Bark)

```yaml
server:
  bind: "0.0.0.0:8787"
  public_url: "https://zhermex.example.com" # optionnel (ou ZHERMEX_PUBLIC_URL) : base des liens web dans les notifs
  cookie_secure: false
  session_ttl_days: 30
  log_format: compact # compact (défaut) | json

uploads:
  max_file_bytes: 10485760          # 10 MiB max par fichier uploadé (défaut)
  max_files_per_message: 10         # 10 pièces jointes max par message (défaut)
  max_message_total_bytes: 26214400 # 25 MiB cumulés max par message (défaut)
  max_inline_text_bytes: 32768      # 32 KiB max pour inliner un fichier texte dans le prompt
  max_inline_total_bytes: 65536     # 64 KiB budget total d'inline texte par message

storage:
  auto_vacuum_migrate: true         # migration one-shot vers auto_vacuum=INCREMENTAL au démarrage (désactivable)
  retention:
    enabled: false                  # opt-in (désactivée par défaut)
    archived_sessions_days: null    # supprime les sessions archivées inactives depuis N jours
    inactive_sessions_days: null    # supprime les sessions non archivées inactives depuis N jours
    run_events_days: null           # purge les run_events de runs terminés de plus de N jours (préserve runs & stats)
    vacuum: false                   # lance PRAGMA incremental_vacuum (ou VACUUM) au-delà de 256 pages libres (~1 Mo)

providers:
  opencode_go:
    kind: openai_compat
    base_url: "https://opencode.ai/zen/go/v1"
    api_key: "${OPENCODE_GO_API_KEY}"
    default_headers:
      x-opencode-session: "${SESSION_ID}"
    prompt_caching:                 # auto (défaut) | enabled | disabled
      prompt_cache_key: auto        # champ prompt_cache_key (OpenAI/OpenRouter/OpenCode)
      cache_control: auto           # breakpoints cache_control éphémères (OpenRouter/Anthropic)

notifiers:
  ios:
    kind: apns
    link_mode: app # app (zhermex://, par défaut pour APNs) | none
    apns:
      team_id: "KC74NH6SS8"
      key_id: "${APNS_KEY_ID}"
      bundle_id: "com.raphaelgc.zhermex"
      private_key: "${APNS_PRIVATE_KEY}" # contenu PEM du .p8 (supporte \n) ou chemin fichier .p8
      # sandbox: true # optionnel ; par défaut utilise l'environnement déclaré par chaque iPhone
      # Les Live Activities réutilisent ce notifier APNs avec le topic `<bundle_id>.push-type.liveactivity`.
      # Aucune clé dédiée n'est requise : l'app iOS enregistre le token d'activité par run.
  bark:
    kind: webhook
    method: POST
    url: "${BARK_WEBHOOK_URL}"
    link_mode: app # web (défaut, via server.public_url) | app (zhermex:// iOS & Desktop) | none
    headers:
      Content-Type: "application/json"
    body_template: |
      {
        "title": {{title | json}},
        "body": {{body | json}},
        "group": {{group | json}},
        "sound": "minuet"{% if url %},
        "url": {{url | json}}{% endif %}
      }

observability:
  otlp:
    enabled: false                           # opt-in (zéro surcharge si false)
    endpoint: "${OTEL_EXPORTER_OTLP_ENDPOINT}"
    protocol: http_protobuf                  # http_protobuf (défaut) | grpc
    service_name: "zhermex"
    headers:
      Authorization: "${OTEL_EXPORTER_OTLP_AUTH}"
    capture_content: false                   # confidentialité par défaut (métadonnées/timings/tokens uniquement)
  model_pricing:                             # optionnel : USD / 1M tokens pour estimer les coûts dans /api/v1/stats
    "anthropic/claude-sonnet-4":
      input_per_million_usd: 3.0
      output_per_million_usd: 15.0

integrations:
  t3_code:
    url: "http://127.0.0.1:3773"             # URL interne HTTP/RPC du worker T3 Code (supporte ${ENV_VAR})
    public_url: "https://app.t3.codes"       # défaut : https://app.t3.codes (liens cliquables)
    # thread_url_template: "{public_url}/threads/{environment_id}/{thread_id}" # optionnel
    token: "${T3CODE_TOKEN}"                 # supporte ${ENV_VAR} et ${SECRET:...}
  github:
    token: "${GITHUB_TOKEN}"                 # supporte ${ENV_VAR} et ${SECRET:...}
```

- **Prompt caching (`providers.<name>.prompt_caching`)** : `auto` (défaut) n'émet `prompt_cache_key` que pour les endpoints OpenAI/OpenRouter/OpenCode/Anthropic connus et les breakpoints `cache_control: {"type": "ephemeral"}` que pour OpenRouter/Anthropic ; `enabled` force l'émission, `disabled` la désactive. Les endpoints locaux/stricts ne reçoivent aucun champ inconnu en mode `auto`.

## Exemple `profile.yaml` (`tools.web_fetch` & `tools.web_search`)

```yaml
tools:
  max_tool_iterations: 50     # nombre max de tours LLM dans la boucle tool-calling (défaut 50)
  web_fetch:
    provider: builtin          # builtin (défaut) | command | none
    command: ""                # pour provider: command (ex: "curl -sL ${URL}" ou "defuddle parse ${URL} --md")
    args: []                   # arguments supplémentaires optionnels (supporte ${URL} et ${ENV_VAR})
  web_search:
    provider: builtin          # builtin (DuckDuckGo HTML, défaut) | http | command | none
    method: GET                # GET ou POST (provider: http)
    url: ""                    # ex: "https://searx.example.com/search?q=${QUERY}&format=json"
    headers: {}                # ex: { Authorization: "Bearer ${TAVILY_API_KEY}" }
    body_template: null        # optionnel pour POST (supporte ${QUERY}, ${LIMIT}, ${ENV_VAR})
    command: ""                # pour provider: command (ex: "ddgr --json -n ${LIMIT} ${QUERY}")
    args: []
  secrets:
    provider: none             # none (défaut) | builtin (AES-256-GCM dans state.db) | openbao (KV v2 sidecar)
    key: null                  # optionnel pour builtin (défaut: env ZHERMEX_SECRETS_KEY)
    url: ""                    # pour openbao (ex: "http://127.0.0.1:8200")
    token: ""                  # pour openbao (ex: "${OPENBAO_TOKEN}")
    mount: "secret"            # mount KV v2 OpenBao (défaut: "secret")
    path_prefix: ""            # préfixe d'isolation par profil (ex: "zhermex/default")
    namespace: null            # header X-Vault-Namespace optionnel

code:
  repos:
    - repo: "owner/my-repo"
      t3_project: "my-repo"
      # base_ref: "origin/main" # optionnel (défaut : origin/<defaultBranchRef>)
  max_per_run: 2               # nombre max d'issues lancées automatiquement par cycle
  retry_after_days: 7          # délai avant relance sans nouveau commentaire humain
  skip_labels: ["draft", "renovate", "dependencies", "question", "wontfix", "blocked", "needs-info", "invalid", "duplicate"]
  tier_high_label: "tier:high"
  tier_low_label: "tier:low"
  models:
    high: "antigravity:gemini-4-neon"
    low: "opencode:opencode-go/deepseek-v4.1-flash"
```

## Backups automatiques & Validation

L'UI `/settings` affiche d'abord les sections **Global** (`/settings/providers`, `notifiers`, `integrations` avec bouton **Test connection**, `server`, `observability`, `tokens`, `global-yaml`), suivies d'un accordéon repliable de tous les **Profiles** (`/settings/profile`, `web`, `mcp`, `secrets`, `code`, `profile-yaml`, éditables directement via `X-Zhermex-Profile` sans changer le profil de chat actif ; redirection des anciens liens `/settings/global` et `/settings/yaml`).

La surface Code (`/code` sur Web, onglet `Code` sur iOS) reste visible tant qu'au moins un profil de l'utilisateur est compatible (`code_enabled_by_profile` : `integrations.t3_code` + `integrations.github` configurés ET au moins un dépôt dans `profile.code.repos`) ; ouvrir `/code` ou l'onglet `Code` depuis un profil non compatible bascule automatiquement vers un profil compatible.

Toute modification via l'UI (`/settings`) ou via l'outil agent `config_patch` :
1. valide le YAML contre les schémas Rust (`GlobalConfig` / `ProfileConfig`),
2. sauvegarde un backup horodaté dans `backups/`,
3. écrit le fichier de manière atomique (`tmp` + `rename`),
4. recharge immédiatement `GlobalConfig` en mémoire (et `profile.yaml` est relu à chaque tour d'agent).
