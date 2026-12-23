# Observabilité & Logs Structurés

Zhermex expose une couche d'observabilité basée sur `tracing`, `tracing-subscriber` et un pont opt-in **OpenTelemetry OTLP** (`tracing-opentelemetry` + `opentelemetry-otlp`) conforme aux conventions sémantiques OpenTelemetry GenAI.

---

## 1. Formats, filtres et export OTLP

| Variable / Clé YAML | Défaut | Description |
| --- | --- | --- |
| `ZHERMEX_LOG` / `RUST_LOG` | `zhermex=info,tower_http=info` | Filtre `EnvFilter` standard (`debug`, `zhermex_server=debug`, etc.). |
| `ZHERMEX_LOG_FORMAT` / `server.log_format` / `--log-format` | `compact` | `compact` (lisible terminal) ou `json` (NDJSON structuré prêt pour Loki / Vector / Datadog / `jq`). |
| `observability.otlp.enabled` | `false` | Active l'export des spans OTLP (zéro overhead lorsque désactivé). |
| `observability.otlp.protocol` | `http_protobuf` | `http_protobuf` (auto-complète `/v1/traces`) ou `grpc`. |
| `observability.otlp.endpoint` / `OTEL_EXPORTER_OTLP_ENDPOINT` | `""` | Endpoint du collecteur OTLP. |
| `observability.otlp.service_name` / `OTEL_SERVICE_NAME` | `zhermex` | Attribut `service.name` des traces. |
| `observability.otlp.capture_content` | `false` | Contrôle l'enregistrement des prompts, complétions et I/O d'outils (tronqués à `8 000` caractères). Voir [§ 4](#4-confidentialité--règles-de-redaction). |

En mode `json`, la sortie utilise `flatten_event(true)` et `with_current_span(true)` : chaque ligne NDJSON expose directement `event` et tous les champs structurés à la racine de l'objet JSON, ainsi que le span courant dans `span`.

---

## 2. Corrélation bout-en-bout

### Champs communs

Chaque événement structuré porte, dès qu'applicables, les champs suivants :

| Champ | Description |
| --- | --- |
| `event` | Identifiant stable en `domaine.action` (ex. `run.started`, `auth.login`, `config.patched`). |
| `request_id` | UUIDv7 généré par le middleware HTTP (ou repris depuis le header entrant `X-Request-Id` s'il est valide : `1..=128` caractères ASCII imprimables), renvoyé en header de réponse `X-Request-Id` et propagé dans les tâches Tokio détachées (`RunManager`, `CronEngine`, `ToolContext`). |
| `run_id` | Identifiant du run d'agent (`""` hors run). |
| `session_id` | Identifiant de la session (`""` hors session). |
| `profile` | Slug du profil actif (vérifié propriétaire côté `AuthContext`). |
| `user_id` | Identifiant interne (UUID) de l'utilisateur authentifié (`""` pour les requêtes anonymes ou tâches planifiées). |
| `source` | Origine du flux : `chat` \| `cron` \| `startup` (`app_intent` réservé pour une future intégration App Intents). |

### Spans OpenTelemetry

```text
http_request (request_id, method, uri, user_id, profile, status, latency_ms)
└── agent.run (run_id, session_id, profile, source, request_id, user_id, gen_ai.*)
    ├── session.auto_title (run_id, session_id, profile, request_id, user_id)
    ├── context.compact (profile, session_id, run_id, model, compacted_messages, summary_chars, duration_ms)
    ├── gen_ai.chat (turn, gen_ai.system, gen_ai.request.model, gen_ai.usage.{input,output,cache_read.input,cache_creation.input}_tokens, ttft_ms, duration_ms)
    └── execute_tool (gen_ai.tool.name, gen_ai.tool.call.id, mcp.server, duration_ms, is_error)

cron.run (cron_id, cron_name, cron.kind, profile, is_manual, status, duration_ms, exit_code)
```

---

## 3. Catalogue complet des événements

### HTTP & Streaming SSE

| Événement | Niveau | Champs spécifiques |
| --- | --- | --- |
| `http.request.completed` | `info` (`/api/*`) / `debug` (SPA) / `error` (`>= 500`) | `request_id`, `user_id`, `profile`, `method`, `path`, `status`, `latency_ms` |
| `stream.connected` | `info` | `stream_kind` (`session` \| `activity`), `request_id`, `session_id`, `profile`, `user_id`, `after_seq` |
| `stream.disconnected` | `info` | `stream_kind`, `request_id`, `session_id`, `profile`, `user_id`, `after_seq`, `replayed_events`, `live_events`, `lagged_events`, `duration_ms` |

### Runs, boucle agent, queue & steer

| Événement | Niveau | Champs spécifiques |
| --- | --- | --- |
| `run.queued` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `model`, `trigger` (`message` \| `retry` \| `queue_drain` \| `steer` \| `cron`) |
| `run.started` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `model` |
| `run.iteration` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `iteration` (1-based), `model`, `message_count`, `tool_count` |
| `run.steered` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `phase` (`requested` \| `applied`), `parts_count`, `chars` |
| `run.cancelled` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `reason` (`user_cancelled` \| `session_deleted`), `partial_output`, `turns`, `duration_ms` |
| `run.failed` | `error` / `warn` (recovery) | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `model`, `error_class`, `turns`, `duration_ms`, `error` (+ `recovered_runs` sur recovery démarrage) |
| `run.finished` | `info` / `error` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `model`, `status`, `turns`, `duration_ms`, `ttft_ms`, `prompt_tokens`, `completion_tokens`, `total_tokens`, `cached_tokens`, `cache_read_input_tokens`, `cache_creation_input_tokens`, `error_class` |
| `llm.turn.completed` | `info` / `warn` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `provider`, `model`, `turn`, `ttft_ms`, `duration_ms`, `prompt_tokens`, `completion_tokens`, `total_tokens`, `cached_tokens`, `cache_read_input_tokens`, `cache_creation_input_tokens`, `finish_reason`, `error_class` |
| `tool.executed` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `tool_name`, `mcp_server`, `tool_call_id`, `duration_ms`, `is_error` |
| `message.committed` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `message_id`, `role`, `parts_count`, `chars` |
| `message.queued` | `info` | `request_id`, `session_id`, `profile`, `user_id`, `queued_id`, `parts_count`, `chars`, `position` (`back` \| `front`) |
| `message.dequeued` | `info` | `request_id`, `session_id`, `profile`, `user_id`, `queued_id`, `reason` (`dispatched` \| `deleted`) |

### Compaction de contexte

| Événement | Niveau | Champs spécifiques |
| --- | --- | --- |
| `context.compaction.started` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `mode` (`auto` \| `manual`), `model`, `messages_to_compact`, `estimated_tokens`, `threshold_tokens` |
| `context.compaction.skipped` | `debug` (`below_threshold`) / `info` (autres) | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `mode`, `reason` (`below_threshold` \| `no_safe_split` \| `empty_summary`), `estimated_tokens`, `threshold_tokens` |
| `context.compaction.completed` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `mode`, `model`, `compacted_messages`, `summary_chars`, `duration_ms` |
| `context.compaction.failed` | `warn` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `mode`, `error_class`, `duration_ms`, `error` |

### Sessions & Pièces jointes

| Événement | Niveau | Champs spécifiques |
| --- | --- | --- |
| `session.created` | `info` | `request_id`, `session_id`, `profile`, `user_id`, `source` |
| `session.deleted` | `info` | `request_id`, `session_id`, `profile`, `user_id` |
| `session.auto_title` | `info` (`updated`) / `warn` (autres) | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `outcome` (`updated` \| `provider_error` \| `llm_error` \| `timeout` \| `empty_title` \| `skipped`), `model`, `duration_ms`, `error_class` |
| `attachment.uploaded` | `info` | `request_id`, `profile`, `user_id`, `attachment_id`, `mime_type`, `size_bytes` |
| `attachment.deleted` | `info` | `request_id`, `profile`, `user_id`, `attachment_id` |
| `attachment.rejected` | `warn` | `request_id`, `profile`, `user_id`, `reason` (`too_large` \| `missing_file_field` \| `empty_file`), `mime_type`, `size_bytes` |
| `assistant_media.attached` | `info` | `profile`, `session_id`, `attachment_id`, `mime_type`, `size_bytes` |
| `assistant_media.rejected` | `warn` | `profile`, `session_id`, `reason` (`not_found` \| `path_not_allowed` \| `not_a_file` \| `empty_file` \| `too_large` \| `too_many_files` \| `message_total_too_large` \| `import_failed`) |

### Authentification & Profils

| Événement | Niveau | Champs spécifiques |
| --- | --- | --- |
| `auth.login` | `info` | `request_id`, `user_id`, `profile`, `token_id`, `method` (`password` \| `dev_fallback` \| `setup`) |
| `auth.login_failed` | `warn` | `request_id`, `user_id`, `reason` (`invalid_credentials` \| `empty_credentials`) |
| `auth.logout` | `info` | `request_id`, `user_id`, `profile`, `token_id` |
| `auth.token_created` | `info` | `request_id`, `user_id`, `profile`, `token_id`, `ttl_days` |
| `auth.token_revoked` | `info` | `request_id`, `user_id`, `profile`, `token_id` |
| `profile.created` | `info` | `request_id`, `user_id`, `profile` |
| `profile.updated` | `info` | `request_id`, `user_id`, `profile` |

### Configuration, Skills & Mémoire

| Événement | Niveau | Champs spécifiques |
| --- | --- | --- |
| `config.patched` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `scope` (`global` \| `profile`), `changed_keys` (liste triée de chemins de clés séparés par `,`), `backup_path`, `actor` (`api` \| `tool`) |
| `skill.created` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `skill_slug`, `actor` (`api` \| `tool`), `source` (`proactive` \| `requested`), `size_bytes` |
| `skill.updated` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `skill_slug`, `actor` (`api` \| `tool`), `source` (`proactive` \| `requested`), `size_bytes` |
| `skill.deleted` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `skill_slug`, `actor` (`api` \| `tool`), `source` (`proactive` \| `requested`), `size_bytes` |
| `skill.preloaded` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source` (`chat` \| `cron`), `skill_slug`, `size_bytes` |
| `skill.reflection.started` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `model` |
| `skill.reflection.skipped` | `debug` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `reason` (`no_tool_calls` \| `explicit_skill_write`) |
| `skill.reflection.completed` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `model`, `outcome` (`updated` \| `none` \| `skipped`), `iterations`, `skills_written`, `duration_ms` |
| `skill.reflection.failed` | `warn` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `model`, `error_class`, `duration_ms`, `error` |
| `memory.updated` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `target` (`memory` \| `user` \| `soul`), `chars`, `actor` (`api` \| `tool`) |
| `revision.restored` | `info` | `request_id`, `profile`, `user_id`, `revision_id`, `new_revision_id`, `kind` (`memory` \| `skill`), `target` |

Les mutations mémoire/skills enregistrent aussi une révision dans `content_revisions` (`state.db`) avec `actor` (`api` \| `tool` \| `restore`), `source` (`manual` \| `requested` \| `proactive` \| `restore`), `session_id` et `run_id` ; le contenu des snapshots n'est jamais loggué.

### Stockage & Maintenance SQLite

| Événement | Niveau | Champs spécifiques |
| --- | --- | --- |
| `storage.retention.removed` | `info` | `profile`, `sessions`, `messages`, `run_events`, `run_events_days`, `freed_bytes` |
| `storage.vacuum.completed` | `info` | `profile`, `mode` (`auto_vacuum_migrate` \| `incremental` \| `full`), `pages_freed`, `freed_bytes`, `duration_ms` |

### Crons

| Événement | Niveau | Champs spécifiques |
| --- | --- | --- |
| `cron.started` | `info` | `request_id`, `profile`, `user_id`, `source` (`cron`), `cron_id`, `cron_name`, `kind`, `is_manual` |
| `cron.skipped` | `info` | `request_id`, `profile`, `user_id`, `source` (`cron`), `cron_id`, `cron_name`, `reason` (`overlap` \| `preflight`) |
| `cron.completed` | `info` | `request_id`, `profile`, `user_id`, `source` (`cron`), `cron_id`, `cron_name`, `kind`, `status`, `duration_ms`, `exit_code` |
| `cron.failed` | `warn` | `request_id`, `profile`, `user_id`, `source` (`cron`), `cron_id`, `cron_name`, `kind`, `error_class`, `duration_ms`, `exit_code`, `error` |

### Notifications

| Événement | Niveau | Champs spécifiques |
| --- | --- | --- |
| `notification.sent` | `info` | `request_id`, `run_id`, `session_id`, `profile`, `user_id`, `source`, `notifier`, `notifier_kind` (`webhook`), `trigger` (`long_run` \| `cron` \| `test` \| `tool`), `status`, `duration_ms` |
| `notification.failed` | `warn` | mêmes champs + `error_class`, `error` (`status = 0` si erreur réseau/config) |
| `notification.skipped` | `debug` | `run_id`, `session_id`, `profile`, `reason` (`live_activity`) |
| `apns.device_registered` / `apns.device_deleted` / `apns.device_pruned` | `info` | `request_id?`, `user_id`, `profile`, `device_id`, `environment`, `status`, `reason` |
| `apns.live_activity_registered` | `info` | `request_id`, `user_id`, `profile`, `run_id`, `session_id`, `environment` |
| `apns.live_activity_sent` | `info` | `run_id`, `session_id`, `profile`, `push_event` (`update` \| `end`), `phase`, `step_count` |
| `apns.live_activity_unregistered` / `apns.live_activity_failed` | `warn` | `run_id`, `session_id`, `profile`, `push_event?`, `phase?`, `status?`, `reason?`, `error?` |

### MCP & Providers LLM

| Événement | Niveau | Champs spécifiques |
| --- | --- | --- |
| `mcp.connected` | `info` | `profile`, `server`, `transport`, `tools_count`, `duration_ms` |
| `mcp.tool.discovered` | `info` | `profile`, `server`, `count` |
| `mcp.disconnected` | `info` | `profile`, `server` |
| `mcp.reload_failed` | `warn` | `profile`, `server`, `transport`, `duration_ms`, `error_class` (`connect_failed` \| `connect_timeout`), `error` |
| `mcp.reloaded` | `info` | `profile`, `total_servers`, `connected_count`, `failed_count`, `duration_ms` |
| `provider.retry` | `warn` | `provider`, `endpoint_host`, `model`, `session_id`, `attempt`, `delay_ms`, `status`, `error_class` |
| `provider.error` | `warn` | `provider`, `endpoint_host`, `model`, `session_id`, `attempt`, `status`, `error_class` (`usage_limit` \| `rate_limit` \| `provider_http` \| `provider_transport`), `error` |

### Capture de contenu opt-in (`capture_content: true` uniquement)

Ces événements ne sont **jamais** émis lorsque `observability.otlp.capture_content` vaut `false` (défaut) :

- `gen_ai.content.prompt` (`gen_ai.prompt`, tronqué à 8 000 caractères)
- `gen_ai.content.completion` (`gen_ai.completion`, tronqué à 8 000 caractères)
- `gen_ai.tool.input` (`tool_arguments`, tronqué à 8 000 caractères)
- `gen_ai.tool.output` (`tool_output`, tronqué à 8 000 caractères)

---

## 4. Confidentialité & règles de redaction

1. **Aucun secret loggué** : mots de passe, tokens bruts, hashes de tokens, cookies, clés API, headers `Authorization`, valeurs de `config.yaml`/`profile.yaml` et URLs webhook (qui peuvent contenir une clé Bark dans le chemin) ne sont jamais émis. Les erreurs HTTP `reqwest` sont filtrées via `without_url()` et les endpoints provider sont réduits à `scheme://host[:port]`.
2. **Aucun contenu par défaut** : lorsque `capture_content: false`, aucun texte de message, de prompt, de complétion, de fichier, de skill, de mémoire ou de notification n'apparaît dans les logs (seuls les compteurs `parts_count`, `chars`, `size_bytes`, `summary_chars` sont enregistrés).
3. **PII minimale** : seuls les identifiants opaques (`user_id`, `session_id`, `run_id`, `token_id`, `attachment_id`) et le slug du profil (`profile`) sont émis — jamais les noms d'utilisateur bruts sur les échecs d'authentification ni les noms de fichiers bruts des pièces jointes.
4. **Classes d'erreur stables (`error_class`)** : `config`, `validation`, `not_found`, `unauthorized`, `forbidden`, `conflict`, `storage`, `provider`, `tool`, `io`, `tool_iteration_limit`, `orphaned_startup_recovery`, `usage_limit`, `rate_limit`, `provider_http`, `provider_transport`, `connect_failed`, `connect_timeout`.

---

### Suivi des tokens en cache
- `TokenUsage` et `usage_json` (runs & messages) persistent `cached_tokens` (OpenAI `prompt_tokens_details.cached_tokens`), `cache_read_input_tokens` et `cache_creation_input_tokens` (Anthropic/OpenRouter) en plus des compteurs historiques.
- Les spans `gen_ai.chat` / `agent.run` enregistrent `gen_ai.usage.cache_read.input_tokens` et `gen_ai.usage.cache_creation.input_tokens`.
- `GET /api/v1/stats` agrège ces compteurs (`cached_tokens`, `cache_read_tokens`, `cache_creation_input_tokens`, `cache_hit_rate`) pour l'onglet Observability et les statistiques de session.
- Le prompt système est scindé en deux messages : préfixe statique (SOUL, runtime, instructions médias, secrets) puis contexte mutable (USER, mémoire, skills, résumé de compaction), afin que les modifications de mémoire/skills n'invalident pas le préfixe caché.

## 5. Exemples de requêtes JSON (`jq`)

```bash
# Suivre tout le cycle de vie d'une requête HTTP jusqu'au run détaché
zhermex serve --log-format json 2>&1 | jq -c 'select(.request_id == "0196...")'

# Lister les échecs de runs et de providers avec leur classe d'erreur
jq -c 'select(.event == "run.failed" or .event == "provider.error") | {timestamp, event, error_class, run_id, profile, error}'

# Auditer les événements d'authentification et de mutation de configuration
jq -c 'select((.event // "") | startswith("auth.") or startswith("config.") or startswith("skill."))'
```
