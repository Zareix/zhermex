# Zhermex — Architecture Technique

## 1. Vision & Principes directeurs

Zhermex est un **agent IA personnel** autonome, léger et optimisé, écrit en **Rust** avec une **webapp embarquée** dans le binaire final.

Principes fondamentaux :
1. **Lite & performant** : un binaire unique autonome (webapp embarquée via `rust-embed`), SQLite embarqué (WAL + FTS5), pas de bots messagerie (Telegram/Discord/etc.), pas de navigateur embarqué (délégué au MCP `bladebro`).
2. **100 % async & déconnexion-proof** : les tours d'agent s'exécutent dans des tâches Tokio indépendantes des connexions HTTP. Perdre la connexion en cours de route ne coupe rien ; la reconnexion rejoue les événements manqués puis reprend le streaming temps réel.
3. **Modulaire par traits & YAML** : chaque composant (`LlmProvider`, `Tool`, `MemoryStore`, `SkillStore`, `SearchProvider`, `Notifier`) est interchangeable via un trait simple ou la configuration YAML.
4. **Auto-piloté par l'agent** : l'agent peut consulter et modifier sa config (validée + backupée), sa mémoire, son `SOUL.md`, ses skills, ses MCPs et ses crons.
5. **Auth simple & Multi-profils natif** : authentification `username`/`password` légère ; chaque utilisateur possède un ou plusieurs profils totalement isolés (dossier, env, mémoire, soul, skills, historique SQLite, crons).
6. **Confiance & garde-fous techniques** : exécution directe des outils sans friction d'approbation, protégée par timeouts, troncature propre, validation de schéma YAML et backup atomique.

---

## 2. Architecture globale

```mermaid
flowchart TD
    Web["Webapp React + TanStack (Bun -> rust-embed)"] -->|"REST + SSE (Cookie / Bearer)"| Api["Axum HTTP / SSE Server"]
    Ios["Client iOS Natif (SwiftUI) / CLI"] -->|"REST + SSE (Bearer)"| Api

    Api --> Auth["Auth Middleware (Argon2id + Session Tokens)"]
    Auth --> GlobalDb["global.db (users, auth_sessions, profiles)"]
    Auth --> ProfileMgr["ProfileManager (isolation par profil)"]

    ProfileMgr --> RunMgr["RunManager (Tokio tasks + broadcast)"]
    ProfileMgr --> CronEng["CronEngine (prompt, script & code)"]
    ProfileMgr --> CfgMgr["ConfigManager (YAML + Hot Reload)"]

    RunMgr --> Loop["AgentLoop"]
    CronEng -->|"type: prompt"| RunMgr
    CronEng -->|"type: script"| Shell["Runner Shell / Python"]
    CronEng -->|"type: code"| CodeEng["CodeEngine (CodeTracker + CodeWorker)"]

    Loop --> Ctx["ContextBuilder (SOUL + MEMORY + USER + Skills index)"]
    Loop --> Llm["LlmProvider (OpenAI-compat SSE)"]
    Loop --> Tools["ToolRegistry"]

    Tools --> Builtins["Outils Natifs (fs, terminal, python, memory, skills, cron, config, fts5, vision, notify, code_issues)"]
    Tools --> Mcp["McpClientManager (rmcp: donsetch, bladebro, ...)"]

    RunMgr --> StateDb["profiles/<id>/state.db (SQLite WAL + FTS5)"]
    CronEng --> StateDb
    RunMgr --> Notifier["Notifier (Webhook / Bark)"]
    CronEng --> Notifier
```

---

## 3. Exécution asynchrone & Streaming résilient

La boucle d'agent est totalement découplée du cycle de vie HTTP :

```mermaid
sequenceDiagram
    participant C as Client (Webapp / iOS)
    participant A as Axum API
    participant R as RunManager (Tokio)
    participant DB as state.db (SQLite WAL)
    participant LLM as LlmProvider / Tools

    C->>A: POST /api/v1/sessions/{id}/messages
    A->>DB: Insert user message + run (status=running)
    A->>R: tokio::spawn(agent_loop)
    A-->>C: 202 Accepted { run_id, message_id }

    C->>A: GET /api/v1/sessions/{id}/stream?after_seq=0
    A->>DB: Replay events where seq > 0
    A->>R: Subscribe broadcast(session_id)
    loop Execution
        R->>LLM: Stream tokens / Execute tools
        R->>DB: Persist RunEvent (seq = N)
        R-->>A: Broadcast RunEvent (seq = N)
        A-->>C: SSE event (id: N, data: JSON)
    end

    Note over C: Coupure reseau / fermeture onglet
    Note over R,LLM: Le run poursuit son execution normalement

    C->>A: Reconnexion: GET /stream?after_seq=42
    A->>DB: Replay events where seq > 42
    A->>R: Subscribe live stream si run actif
    A-->>C: Rattrapage sans perte + temps reel
```

### Détails clés
- **Séquence monotone** : chaque événement d'une session porte un `seq` strictement croissant.
- **Événements typés** : `run.started`, `thinking.delta`, `text.delta`, `tool.started`, `tool.output`, `tool.finished`, `message.committed`, `run.completed`, `run.failed`, `run.cancelled`.
- **Coalescing intelligent** : les deltas haute fréquence (`text.delta`, `thinking.delta`, `tool.output`) sont diffusés immédiatement en mémoire sur le `broadcast` et flushés par lots courts (~100 ms ou avant chaque transition d'état) dans `run_events` pour ménager SQLite tout en assurant une reprise propre.
- **Multi-clients simultané** : la webapp et l'app iOS peuvent observer le même run en direct.
- **Live Activities iOS** : l'app iOS enregistre son `activity_push_token` via `POST /api/v1/runs/{id}/live-activity` (une seule activité par session, un nouveau run remplace le token précédent ; un token tardif pour un run terminé renvoie `registered: false` + `run_status`) ; `RunManager` pousse les transitions clés (`thinking`, `tool_started`, `streaming`) et les changements de titre (`SessionUpdated` / renommage manuel) via APNs (`apns-push-type: liveactivity`, topic `<bundle_id>.push-type.liveactivity`) sans jamais envoyer de push par delta texte. À la fin du run, un push `update` alertant (état terminal + `alert`/`sound`) précède le `end` avec `dismissal-date`, et remplace la notification APNs de long run (les notifiers Bark/webhook restent inchangés). Le contenu Live Activity porte le titre de session (`sessionTitle`) et l'avatar du profil ; côté app, `staleDate`, la réconciliation sur `active_run` / `/api/v1/events` et un sweep au lancement/retour au premier plan ferment les activités orphelines ou dépassées.

---

## 4. Structure du dépôt & Stack technique

```text
zhermex/
├── Cargo.toml                   # Workspace Cargo
├── Justfile                     # Commandes dev/build/test cross-platform (macOS + NixOS)
├── flake.nix                    # DevShell NixOS optionnel (Rust, cc, just, bun, python3, uv)
├── docs/                        # Documentation locale (futur wiki + lisible par l'agent)
├── crates/
│   ├── zhermex-core/            # Traits, types domaine, AgentLoop, ContextBuilder, Config, Profiles
│   ├── zhermex-providers/       # OpenAiCompatProvider (streaming, tools, reasoning, vision)
│   ├── zhermex-storage/         # SQLite global.db + state.db (rusqlite bundled + WAL + FTS5)
│   ├── zhermex-tools/           # Outils natifs + McpClientManager (rmcp) + Notifier (Webhook/Bark)
│   ├── zhermex-server/          # Axum API, Auth, OpenAPI (utoipa), RunManager, CronEngine, rust-embed
│   └── zhermex-cli/             # Binaire final `zhermex` (serve, init, user, profile, doctor)
└── web/                         # Bun + Vite + React + TanStack Router/Query + Tailwind v4 + shadcn/ui
    ├── package.json
    ├── vite.config.ts
    └── src/
```

### Dépendances Rust principales
- **Runtime & Web** : `tokio`, `axum`, `tower-http`, `utoipa` (OpenAPI 3.1).
- **Auth** : `argon2` (hash Argon2id des mots de passe), `rand`, `sha2` (tokens de session opaques).
- **Stockage** : `rusqlite` (`bundled`, `modern_sqlite`) + WAL + FTS5.
- **HTTP & LLM** : `reqwest` (`rustls-tls`, `stream`, `json`), `eventsource-stream`.
- **Config** : `serde`, `serde_yml` (ou `serde_yaml_ng`), `schemars`.
- **Outils & MCP** : `rmcp` (SDK officiel MCP Rust), `ignore` + `grep-searcher` + `grep-regex` (ripgrep in-process), `croner` + `chrono-tz`.
- **Assets embarqués** : `rust-embed` + `mime_guess`.
- **Logs & Observabilité** : `tracing` + `tracing-subscriber` (`compact` / `json` NDJSON), middleware HTTP `X-Request-Id`, catalogue complet d'événements structurés corrélés (`request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`), et pont opt-in `tracing-opentelemetry` + `opentelemetry-otlp` (`http_protobuf` / `grpc`) suivant les conventions sémantiques OpenTelemetry GenAI (`agent.run` → `gen_ai.chat`, `execute_tool`, `context.compact`, `cron.run`). Voir [OBSERVABILITY.md](./OBSERVABILITY.md).

---

## 5. Arborescence Runtime, Auth & Multi-Profils

Racine configurable via `ZHERMEX_HOME` (défaut : `~/.zhermex`).

```text
$ZHERMEX_HOME/
├── config.yaml                  # Config globale (server, providers partages, notifiers)
├── global.db                    # SQLite (WAL): users, auth_sessions, profiles
└── profiles/
    └── <profile_id>/            # Un dossier par profil, 100 % isole (ex: "default")
        ├── profile.yaml         # Overrides (modele, MCPs, outils, env, limites, notifs)
        ├── SOUL.md              # Personnalite & directives permanentes
        ├── MEMORY.md            # Memoire long terme curate par l'agent (injectee)
        ├── USER.md              # Preferences & contexte utilisateur (injectee)
        ├── skills/              # Compatible agentskills.io (<skill>/SKILL.md + scripts/, catégories en sous-dossiers ; historique dans state.db)
        ├── uploads/             # Pièces jointes chat isolées par profil (UUIDv7, nettoyées à la suppression de session)
        ├── workspace/           # CWD par defaut pour terminal et execute_code
        ├── state.db             # SQLite (WAL + FTS5): sessions, messages, attachments, runs, events, crons, révisions mémoire/skills
        ├── .mcp-tool-cache.json # Cache des schémas MCP (empreinte SHA-256, lazy-spawn + idle-TTL)
        └── backups/             # Snapshots automatiques avant mutation config
```

### Authentification & Isolation Utilisateur / Profil

- **Utilisateurs (`global.db`)** :
  - `users(id, username UNIQUE, password_hash, role ['admin'|'user'], default_profile_id, created_at)`
  - `auth_sessions(id, user_id, token_hash UNIQUE, label, expires_at, last_used_at, created_at)`
  - `profiles(id, owner_user_id, slug, display_name, enabled, created_at)`
  - `apns_devices(id, user_id, device_token UNIQUE, environment ['sandbox'|'production'], push_to_start_token, label, created_at, updated_at)`
- **Bootstrap premier démarrage** :
  - Si `users` est vide : possibilité de créer le premier compte admin via `zhermex init`, `zhermex user create`, variables d'env `ZHERMEX_ADMIN_USER` / `ZHERMEX_ADMIN_PASSWORD`, ou endpoint unique `POST /api/v1/auth/setup` (verrouillé dès qu'un utilisateur existe).
  - La création d'un utilisateur provisionne automatiquement son profil personnel dédié (`profiles/<slug>/`).
- **Transport du token** :
  - **Webapp** : cookie `HttpOnly; SameSite=Lax` posé par `POST /api/v1/auth/login` (plus `Secure` si HTTPS).
  - **iOS / API / CLI** : header `Authorization: Bearer <token>` retourné par `/api/v1/auth/login` (ou token longue durée créé via `/api/v1/auth/tokens`).
- **Sélection du profil** :
  - Par défaut : `user.default_profile_id`.
  - En multi-profils : header optionnel `X-Zhermex-Profile: <profile_id>` (vérifié contre `owner_user_id == auth.user_id`).

---

## 6. Configuration YAML & Variables d'Environnement

### Variables d'environnement supportées
- `ZHERMEX_HOME` : dossier racine des données (défaut `~/.zhermex`).
- `ZHERMEX_BIND` : override `host:port` (défaut `127.0.0.1:8787`).
- `ZHERMEX_LOG` : filtre de logs `tracing` (défaut `zhermex=info`).
- `ZHERMEX_LOG_FORMAT` : format des logs (`compact` par défaut ou `json`, surcharge `server.log_format`).
- `ZHERMEX_ADMIN_USER` / `ZHERMEX_ADMIN_PASSWORD` : bootstrap optionnel du premier utilisateur admin.
- **Interpolation `${VAR_NAME}`** : résolue à la lecture dans les champs YAML (API keys, URLs Bark) sans jamais écrire les secrets résolus sur disque lors d'un `config_patch`.

### Exemple `config.yaml` (global)

```yaml
server:
  bind: "0.0.0.0:8787"
  cookie_secure: false          # true derriere reverse proxy HTTPS
  session_ttl_days: 30
  log_format: "compact"         # "compact" (defaut) ou "json"

providers:
  openrouter:
    kind: "openai_compat"
    base_url: "https://openrouter.ai/api/v1"
    api_key: "${OPENROUTER_API_KEY}"
    default_headers:
      HTTP-Referer: "https://zhermex.local"
      X-Title: "Zhermex"
  local_llm:
    kind: "openai_compat"
    base_url: "http://127.0.0.1:8080/v1"
    api_key: "none"

notifiers:
  bark:
    kind: "webhook"
    method: "POST"
    url: "${BARK_WEBHOOK_URL}"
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
```

### Exemple `profiles/<id>/profile.yaml`

```yaml
model:
  provider: "openrouter"
  name: "anthropic/claude-sonnet-4"
  temperature: 0.7
  max_tokens: 8192

vision_model:
  provider: "openrouter"
  name: "anthropic/claude-sonnet-4"

context:
  compaction_threshold_tokens: 100000

env: {}

tools:
  web_search:
    provider: "none"            # Pluggable (searxng/brave/tavily) ou via MCP donsetch

mcp_servers:
  donsetch:
    transport: "stdio"
    command: "donsetch-mcp"
    args: []
    env: {}
  bladebro:
    transport: "stdio"
    command: "bladebro-mcp"
    args: []

notifications:
  default_notifier: "bark"
  on_long_run_secs: 60
  on_cron_failure: true
```

---

## 7. Traits Modulaires (`zhermex-core`)

```rust
#[async_trait]
pub trait LlmProvider: Send + Sync {
    async fn stream_chat(
        &self,
        req: ChatRequest,
    ) -> Result<Pin<Box<dyn Stream<Item = Result<LlmEvent>> + Send>>>;
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn definition(&self) -> ToolDefinition;
    async fn execute(&self, ctx: &ToolContext, args: serde_json::Value) -> Result<ToolOutput>;
}

#[async_trait]
pub trait MemoryStore: Send + Sync {
    async fn render_for_prompt(&self) -> Result<String>;
    async fn read(&self, target: MemoryTarget) -> Result<String>;
    async fn write(&self, target: MemoryTarget, content: &str) -> Result<()>;
    async fn patch(&self, target: MemoryTarget, old: &str, new: &str) -> Result<()>;
}

#[async_trait]
pub trait SearchProvider: Send + Sync {
    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>>;
}

#[async_trait]
pub trait Notifier: Send + Sync {
    async fn send(&self, msg: Notification) -> Result<()>;
}

#[async_trait]
pub trait CodeTracker: Send + Sync {
    fn kind(&self) -> &'static str;
    async fn test_connection(&self) -> Result<TrackerConnectionStatus>;
    async fn scan_repo(&self, repo: &str) -> Result<TrackedRepoSnapshot>;
}

#[async_trait]
pub trait CodeWorker: Send + Sync {
    fn kind(&self) -> &'static str;
    async fn test_connection(&self) -> Result<WorkerConnectionStatus>;
    async fn launch_issue(&self, req: &WorkerLaunchRequest) -> Result<WorkerLaunchResult>;
    fn build_session_url(&self, environment_id: &str, thread_id: &str) -> Option<String>;
    async fn list_skills(
        &self,
        _project: Option<&str>,
        _provider_instance: Option<&str>,
    ) -> Result<Vec<WorkerSkillInfo>>;
    async fn thread_state(&self, _thread_id: &str) -> WorkerThreadState;
}
```

### Orchestration Code native (`CodeEngine`)
- **`CodeTracker`** : implémenté par `GitHubCodeTracker` via `reqwest` natif (GraphQL + REST GitHub, zéro dépendance `gh` CLI).
- **`CodeWorker`** : implémenté par `T3CodeWorker` (HTTP descriptor/projects/ws-ticket + Effect RPC WebSocket v2 via `tokio-tungstenite`, y compris `server.refreshProviders` / `server.getConfig` pour lister les skills chargées, et `GET /api/orchestration/threads/<id>` pour classifier un thread `Active | Settled | Unknown` d'après `projection.runs[].status` et les `runtimeRequests` en attente).
- **`CodeEngine`** (`crates/zhermex-tools/src/code/`) : moteur partagé exposant les primitives atomiques `scan_repos`, `evaluate_issue`, `launch_issue`, `launch_thread`, `list_thread_launches`, `list_skills` et `run_cycle`, réutilisées à l'identique par `CronKind::Code`, la CLI `zhermex code`, l'outil natif `code_issues` et l'API REST `/api/v1/code/*`. `list_thread_launches` réconcilie jusqu'à 20 threads `launched` par appel (statut T3 `Settled` → ligne persistée `settled` et masquée par défaut ; `Active`/`Unknown` restent `launched`). Les issues « Dependency Dashboard » de Renovate (`is_renovate_dependency_dashboard`) sont exclues sans condition lors de l'évaluation.
- **`CronKind::Code`** : s'exécute in-process à 0 token LLM avec diagnostics via `tracing` uniquement, ouvre une session cron simplifiée lorsqu'une action a lieu et reste silencieux (`on_output`) lorsqu'il n'y a rien à lancer.

---

## 8. Catalogue des Outils

| Catégorie | Outil | Description |
| :--- | :--- | :--- |
| **Fichiers** | `read_file` | Lecture par plages de lignes avec garde-fou de taille. |
| | `write_file` | Écriture atomique + création des dossiers parents. |
| | `patch` | Remplacement exact search/replace (vérification d'unicité). |
| | `search_files` | Recherche regex/glob native (`ignore` + `grep-searcher`, perf ripgrep). |
| **Exécution** | `terminal` | Exécution shell dans `workspace` + env profil, timeout, streaming live vers SSE. |
| | `execute_code` | Exécution de script Python via `uv run python` dans `workspace` + env profil. |
| **Mémoire** | `memory_read` | Lecture de `MEMORY.md`, `USER.md` ou `SOUL.md`. |
| | `memory_write` | Mise à jour ou patch ciblé avec budget de caractères ; chaque mutation crée une révision (`content_revisions`, `actor: "tool"`, `source: "requested"`, `session_id`/`run_id`). |
| **Skills** | `skill_view` | Liste les skills ou lit le `SKILL.md` / fichier annexe (progressive disclosure). |
| | `skill_manage` | Chat : uniquement sur demande explicite (`source: "requested"`, suppression après confirmation). Capture proactive asynchrone après la réponse via **skill reflection** détachée (outils `skill_view` + `skill_manage` en mode reflection : max 3 écritures, frontmatter/taille 64 Kio validés, secrets refusés, création d'une révision de contenu complète dans `state.db` à chaque mutation (`proactive`/`requested`, suppression enregistrée avec ses fichiers pour restauration), `create` refusé sur slug existant, jamais de suppression). La mémoire reste synchrone dans le process principal. |
| **Crons** | `cron_manage` | `list`, `create`, `update`, `pause`, `resume`, `delete`, `run_now`, `logs` (`prompt`, `script` & `code`). |
| **Code** | `code_issues` | Orchestration d'issues (`list`, `run`, `launch`). |
| **Sessions** | `session_search` | Recherche FTS5 dans les anciennes sessions du profil. |
| | `session_read` | Lecture des messages d'une session passée. |
| **Config** | `config_read` | Lecture de la config (secrets masqués). |
| | `config_patch` | Patch YAML validé + backup auto (`backups/`) + hot-reload (modèle, MCPs, env, notifs). |
| **Vision** | `vision_analyze` | Analyse d'images locales ou URLs via `vision_model`. |
| **Notifs** | `notify` | Envoi d'une notification via le `Notifier` configuré (ex: Bark). |
| **MCP** | `mcp__<srv>__*` | Exposition dynamique des outils des serveurs MCP (`donsetch`, `bladebro`, etc.). |
| **Web** | `web_search` | Optionnel si un `SearchProvider` natif est configuré, sinon via MCP `donsetch`. |

---

## 9. Modèle SQLite (`state.db` par profil)

- **`sessions`** : `id`, `title`, `created_at`, `updated_at`, `source` (`chat` | `cron`), `cron_id`, `model_override`, `archived`, `summary`.
- **Prompt caching** : `ContextBuilder` isole le préfixe statique (SOUL, environnement, instructions médias, secrets) dans un premier message système et le contexte mutable (`<user_context>`, `<memory>`, `<available_skills>`, `<preloaded_skills>` pour les skills invoqués via `/slug` ou `skills: [...]`, `<conversation_summary>`) dans un second ; `OpenAiCompatProvider` émet `prompt_cache_key` et/ou des breakpoints `cache_control: {"type": "ephemeral"}` (système stable, définitions d'outils, frontière de l'historique) selon `providers.<name>.prompt_caching` et la détection de l'endpoint.
- **`messages`** : `id`, `session_id`, `run_id`, `role`, `content_json`, `token_usage_json`, `created_at`.
- **`messages_fts`** *(FTS5)* : indexe `session_id`, `message_id`, `plain_text` via triggers sur `messages`.
- **`runs`** : `id`, `session_id`, `status` (`queued` | `running` | `completed` | `failed` | `cancelled`), `started_at`, `finished_at`, `error`, `last_seq`, `model_used`, `usage_json` (inclut `cached_tokens`, `cache_read_input_tokens`, `cache_creation_input_tokens`), `ttft_ms`, `turns_count`.
- **`run_events`** : `run_id`, `session_id`, `seq`, `event_type`, `payload_json`, `created_at`.
- **`attachments`** : `id`, `session_id`, `message_id`, `filename`, `mime_type`, `size_bytes`, `storage_name`, `sha256`, `created_at` (métadonnées des pièces jointes chat ; les octets résident dans `profiles/<slug>/uploads/<storage_name>` pour garder `messages`/`queued_messages` compacts).
- **`tool_executions`** : `id`, `run_id`, `session_id`, `tool_call_id`, `tool_name`, `mcp_server`, `duration_ms`, `is_error`, `created_at` (agrégations latence & taux d'erreur pour `/api/v1/stats`).
- **`crons`** : `id`, `name`, `enabled`, `schedule`, `timezone`, `kind` (`prompt` | `script` | `code`), `payload_json`, `notify_policy`, `notifier_name`, `notify_group`, `hide_from_sessions`, `next_run_at`, `last_run_at`, `last_status`.
- **`cron_runs`** : `id`, `cron_id`, `run_id`, `session_id`, `status` (`ok` | `skipped_preflight` | `error`), `exit_code`, `output_excerpt`, `started_at`, `finished_at`.
- **`code_issue_launches`** : `id`, `repo`, `issue_number`, `issue_title`, `issue_url`, `status`, `tier`, `model`, `t3_project`, `environment_id`, `thread_id`, `error`, `launched_at`, `last_human_comment_at`, `launch_count`, `updated_at` (`UNIQUE(repo, issue_number)` — historique de lancement et persistance `environment_id` + `thread_id` + `launch_count`, sans snapshot complet des issues).
- **`code_thread_launches`** : `id`, `repo`, `t3_project`, `title`, `prompt`, `status` (`launched` | `failed` | `settled`), `tier`, `model`, `base_ref`, `environment_id`, `thread_id`, `error`, `launched_at`, `updated_at` (historique des threads T3 libres lancés hors issue GitHub ; `settled` est persisté quand T3 classe tous les runs en état terminal sans demande en attente, avec `updated_at` = date de détection).
- **`secrets`** : `name`, `description`, `nonce`, `ciphertext`, `created_at`, `updated_at` (coffre AEAD `AES-256-GCM` intégré lorsque `tools.secrets.provider: builtin`, chiffré par `ZHERMEX_SECRETS_KEY` avec AAD lié au nom ; ou délégué à OpenBao KV v2 via `SecretProvider`).
- **`content_revisions`** : `id`, `kind` (`memory` | `skill`), `target` (cible mémoire ou slug complet de skill), `action` (`created` | `updated` | `deleted` | `restored`), `actor` (`api` | `tool` | `restore`), `source` (`manual` | `requested` | `proactive` | `restore`), `session_id`, `run_id`, `snapshot_json` (fichiers encodés base64, y compris fichiers annexes et contenu supprimé), `size_bytes`, `files_count`, `created_at`. Rétention intégrée : les 50 révisions les plus récentes par `(kind, target)` sont conservées. Remplace l'ancien dossier plat `skills/.backups/`.

---

## 10. Contrat API REST + SSE (`/api/v1`)

### Public / Auth
- `GET /api/v1/health`
- `GET /api/v1/auth/status` (indique si setup initial requis + état de session)
- `POST /api/v1/auth/setup` (crée le premier admin + son profil — actif uniquement si 0 user)
- `POST /api/v1/auth/login` (pose cookie `HttpOnly` + retourne `{ token, user, default_profile }`)
- `POST /api/v1/auth/logout`
- `GET /api/v1/auth/me`
- `GET /api/v1/auth/tokens` · `POST /api/v1/auth/tokens` · `DELETE /api/v1/auth/tokens/{id}`

### Protégé (Cookie ou `Authorization: Bearer`)
- **OpenAPI** : `GET /api/v1/openapi.json`
- **Observabilité & Santé** : `GET /api/v1/stats` (alias `/api/v1/usage`) · `GET /api/v1/health/details`
- **Profils** : `GET /api/v1/profiles` · `POST /api/v1/profiles`
- **Sessions & Streaming** :
  - `GET /api/v1/sessions` · `POST /api/v1/sessions` · `GET /api/v1/sessions/{id}` · `PATCH /api/v1/sessions/{id}` · `DELETE /api/v1/sessions/{id}`
  - `GET /api/v1/sessions/search?q=...`
  - `POST /api/v1/sessions/{id}/messages` → `202 { run_id, message_id }` (accepte `content` ou `parts`, dont `ContentPart::Attachment`)
  - `GET /api/v1/sessions/{id}/stream?after_seq=N` → SSE (replay + live + heartbeat 15s)
  - `POST /api/v1/runs/{run_id}/cancel`
- **Pièces jointes (Uploads)** :
  - `POST /api/v1/attachments` (`multipart/form-data`, limites configurables dans `config.yaml` → `uploads.*`) → `201 { id, filename, mime_type, size_bytes, is_image, created_at, url }`
  - `GET /api/v1/attachments/{id}` (auth Cookie + `?profile=<slug>` ou `Authorization: Bearer`, `X-Content-Type-Options: nosniff`, `inline` uniquement pour PNG/JPEG/WebP/GIF)
  - `DELETE /api/v1/attachments/{id}` (supprime un brouillon non attaché → `204`)

- **Pièces jointes assistant (`MEDIA:<path>` & `MEDIA:<url>`)** :
  - Convention compatible Hermes : un message assistant (ou la sortie d'un cron `script`) peut attacher des fichiers/images générés via `MEDIA:<path>` (un par ligne, hors blocs de code ; chemins relatifs résolus contre le workspace) ou intégrer une page web externe via `MEDIA:https://...` / `MEDIA:http://...` (persistée en `ContentPart::EmbedUrl`, validée sans identifiants intégrés ni schémas dangereux `javascript:`/`data:`/`file://`). Le contrat est documenté dans la section `<media_attachments>` du prompt système (`ContextBuilder`, statique par profil pour préserver les caches KV/prompt LLM).
  - **Frontière de sécurité** : les chemins locaux sont canonisés (safe contre les symlinks) et strictement restreints au workspace du profil (`profiles/<slug>/workspace`) et à `/tmp` (plus `std::env::temp_dir()`) ; tout autre chemin hôte est rejeté.
  - Les fichiers acceptés sont importés dans `profiles/<slug>/uploads/`, liés au `message_id` de l'assistant commité dans SQLite (`attachments`), puis rendus inline (images), en aperçu HTML sandboxé offline (`.html` sous CSP stricte `default-src 'none'`, `sandbox="allow-scripts"` côté Web / `WKWebView` non-persistant côté iOS — toujours servis en `Content-Disposition: attachment` par le serveur) ou téléchargeables dans les UIs de chat Web et Mobile ; les `EmbedUrl` sont rendues en iframe sandboxée côté Web (`EmbedUrlBlock`) et en `WKWebView` non-persistant côté iOS (`EmbedUrlView`) avec ouverture plein écran et lien externe.
- **Mémoire & Soul** : `GET /api/v1/memory/{target}` · `PUT /api/v1/memory/{target}`
- **Skills** : `GET /api/v1/skills` · `GET /api/v1/skills/{name}` · `PUT /api/v1/skills/{name}` · `DELETE /api/v1/skills/{name}`
- **Versioning mémoire & skills** : `GET /api/v1/revisions?kind=...&target=...` · `GET /api/v1/revision-targets?kind=...` · `GET /api/v1/revisions/{id}` · `GET /api/v1/revisions/{id}/diff` · `POST /api/v1/revisions/{id}/restore` (restauration non destructive : crée une nouvelle révision `restored`)
- **Crons** : `GET /api/v1/crons` · `POST /api/v1/crons` · `PATCH /api/v1/crons/{id}` · `DELETE /api/v1/crons/{id}` · `POST /api/v1/crons/{id}/run` · `GET /api/v1/crons/{id}/runs`
- **Code** : `GET /api/v1/code/issues?repo=...` · `POST /api/v1/code/launch` · `POST /api/v1/code/threads` · `GET /api/v1/code/threads?repo=...` · `GET /api/v1/code/skills?repo=...&tier=...` · `POST /api/v1/code/run` · `POST /api/v1/code/test` (visibilité pilotée par `code_enabled_by_profile` sur `/auth/status` et `/auth/me` — affichée tant qu'au moins un profil est compatible, avec auto-switch vers un profil compatible à l'ouverture ; `code_enabled` reste exposé pour le profil actif et `/config`)
- **Config, Notifs & MCP** : `GET /api/v1/config` · `PUT /api/v1/config` · `POST /api/v1/notify/test` · `GET/POST /api/v1/devices/apns` · `DELETE /api/v1/devices/apns/{token}` · `GET /api/v1/mcp/status` · `POST /api/v1/mcp/reload`

---

## 11. Webapp Embarquée (`web/`)

- **Runtime & Package Manager** : **Bun only** (`bun install`, `bun run dev`, `bun run build`).
- **Stack** : Vite + React 19 + TypeScript + TanStack Router + TanStack Query + Tailwind CSS v4 + shadcn/ui.
- **Authentification** : page Login (et Setup initial si 0 utilisateur) utilisant les cookies `HttpOnly`, transparente sur les reconnexions SSE.
- **Vues** : Chat temps réel (streaming markdown via `streamdown`, coloration Shiki, diagrammes Mermaid via `pele`, formules LaTeX inline/bloc via `@streamdown/math` + `katex`, thinking replié par défaut et absorbé comme step du groupe de tool calls live courant, groupe de tool calls replié par défaut via `Trace`, avatar du profil + chrono écoulé affichés en continu pendant tout le run — thinking, outils et streaming texte — sans doublon à la bascule live → commité, puis durée finale en footer, cancel, images), **vue simplifiée centrée plein écran pour les sessions cron** (`prompt`, `script` & `code` produisant une sortie ou échouant, avec bascule discrète vers le thread complet), écran dédié `/code` (visible tant qu'au moins un profil est `code_enabled`, avec bascule automatique vers un profil compatible à l'ouverture), Recherche FTS5, Éditeur Mémoire/Soul avec historique de versions (diff + restauration), Skills avec historique et récupération des skills supprimés, Crons (logs & Run now), Config & Statut MCP. Changer de profil via le sélecteur conserve la route courante (plus de redirection forcée vers `/`).
- **Client iOS (`mobile/`)** : App SwiftUI native iOS 26+ (`ZhermexCore` SPM + `MarkdownParser` streaming), avec onglet conditionnel `Code` (4e onglet, visible tant qu'au moins un profil est `code_enabled` avec auto-switch vers un profil compatible à la sélection : issues GitHub, lancement de threads libres `New Thread` avec mentions `$skill` et aperçu `dry-run`, et historique `Launched Threads`), rendu offline des diagrammes Mermaid (`pele`) et des formules LaTeX inline & bloc (`katex` + polices `.woff2` embarquées) via `WKWebView` dans `MermaidDiagramView` et `MathContentView` (ressources générées via `bun mobile/scripts/build-renderers.mjs`).
- **Préférences UI locales** : le thème 3 modes et l'affichage des sessions cron sont persistés côté client dans `localStorage` ; l'avatar du **New chat** est toujours interactif (survol/clic via `bot-avatars`), tandis que les autres avatars (`ProfileBotAvatar` 14–24 px / sidebar) restent non interactifs et sans saut spontané.
- **Embed** : `bun run build` produit `web/dist`, embarqué dans `zhermex` via `rust-embed` avec SPA fallback sur `index.html`. En dev, `just dev` lance le serveur Rust + Vite HMR avec proxy `/api`.
