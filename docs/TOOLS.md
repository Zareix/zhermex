# Catalogue des Outils Zhermex

Zhermex expose un registre unifié (`ToolRegistry`) combinant ses outils natifs Rust et, en Phase 3, les outils MCP dynamiques (`mcp__<server>__*`).

## Outils natifs (Phase 2)

| Outil | Paramètres clés | Rôle |
| :--- | :--- | :--- |
| `read_file` | `path`, `start_line?`, `end_line?` | Lit un fichier UTF-8 (chemins relatifs résolus depuis `workspace/`). |
| `write_file` | `path`, `content` | Écriture atomique + création automatique des dossiers parents. |
| `patch` | `path`, `old_text`, `new_text`, `replace_all?` | Remplacement exact avec vérification d'unicité par défaut. |
| `search_files` | `pattern`, `path?`, `glob?`, `max_results?` | Recherche regex native Rust (`ignore` + `grep-searcher`, respecte `.gitignore`). |
| `terminal` | `command`, `cwd?`, `timeout_secs?` | Exécute une commande shell (`sh -c`) avec env profil et streaming live vers SSE (`ToolOutput`). |
| `execute_code` | `code`, `timeout_secs?` | Exécute un script Python via `uv run python` dans `workspace/` avec env profil. |
| `memory_read` | `target` (`memory` \| `user` \| `soul`) | Lit `MEMORY.md`, `USER.md` ou `SOUL.md` avec indicateur de taille conseillée (non bloquant). |
| `memory_write` | `target`, `mode` (`replace` \| `append` \| `patch`), `content`, `old_text?` | Met à jour la mémoire / le soul sans limite bloquante (alerte informative si volume élevé). Chaque mutation enregistre une révision dans `state.db` (`actor: "tool"`, `source: "requested"`, `session_id`, `run_id`). |
| `skill_view` | `name?`, `file?` | Liste les skills ou charge le `SKILL.md` complet / un fichier annexe à la demande. `name` accepte un slug catégorisé (`devops/dockstack-api`) ou un nom court unique. |
| `skill_manage` | `action` (`create` \| `update` \| `patch` \| `delete`), `name`, `source?` (`requested` \| `proactive`), `description?`, `content?`, `old_text?` | Crée ou maintient les skills (`agentskills.io`), y compris dans des sous-dossiers de catégorie (`skills/<catégorie>/<slug>/SKILL.md`). Dans le chat, uniquement sur demande explicite de l'utilisateur (`source: "requested"`), y compris pour `delete` après confirmation. La capture proactive tourne **de manière asynchrone après la réponse** dans une réflexion dédiée (`skill.reflection.*`, max 3 écritures proactives, jamais de suppression) : frontmatter validé (`name`, `description`), taille max 64 Kio, secrets/credentials refusés, chaque mutation (`create`/`update`/`patch`/`delete`, suppression comprise avec ses fichiers annexes) enregistre une révision complète dans `content_revisions` (`actor: "tool"`, `source: "requested"` ou `"proactive"`), `create` refusé si le slug existe déjà (préférer `patch`). La mémoire reste écrite de façon synchrone dans le process principal. |
| `session_search` | `query`, `limit?` | Recherche full-text SQLite FTS5 dans les anciennes sessions du profil. |
| `session_read` | `session_id`, `limit?` | Lit les messages d'une session passée. |
| `config_read` | `scope?` (`profile` \| `global`) | Lit `profile.yaml` ou `config.yaml` (secrets littéraux masqués). |
| `config_patch` | `scope?`, `patch` | Fusionne un patch JSON sur la config, valide le schéma, crée un backup et recharge. |
| `web_fetch` | `url`, `max_chars?`, `raw?` | Récupère une page web via le `WebFetchProvider` configuré (`builtin` Rust HTTP→Markdown, `command` CLI personnalisée avec `${URL}`, ou `none` pour désactiver si servi par MCP ex: DonSeTch). |
| `web_search` | `query`, `limit?` | Recherche web via le `SearchProvider` configuré (`builtin` DuckDuckGo HTML sans clé, `http` générique SearXNG/Brave/Tavily/Serper avec `${QUERY}`/`${LIMIT}`, `command` CLI personnalisée, ou `none` si servi par MCP). |
| `vision_analyze` | `image`, `prompt?` | Analyse une image locale (base64) ou URL via `vision_model`. |
| `notify` | `title`, `body`, `url?`, `group?`, `notifier?` | Envoie une notification push via un notifier configuré (ex: Bark). |
| `cron_manage` | `action`, `id?`, `name?`, `schedule?`, `timezone?`, `kind?`, `prompt?`, `command?`, `preflight?`, `skills?`, `dry_run?`, `no_cleanup?`, `max_per_run?`, `hide_from_sessions?` | Crée, met à jour, met en pause, reprend, supprime, consulte l'historique ou déclenche manuellement les crons (`prompt`, `script` 0 token ou `code` 0 token). `hide_from_sessions` masque ses sessions de l'historique. |
| `code_issues` | `action` (`list` \| `run` \| `launch` \| `cleanup`), `repo?`, `issue_number?`, `tier?`, `dry_run?`, `no_cleanup?`, `max_per_run?`, `force?` | Inspecte et orchestre le pipeline d'issues Code (`list` pour scanner/évaluer, `run` pour lancer un cycle auto + cleanup, `launch` pour lancer une issue précise, `cleanup` pour purger les branches obsolètes). |
| `mcp_reload` | *(aucun)* | Reconnecte tous les serveurs MCP de `profile.yaml` (`stdio` & `Streamable HTTP`) et rafraîchit les outils `mcp__<server>__*`. |
| `request_secret` | `label`, `description`, `name`, `timeout_secs?` | Met en pause le run, affiche une invite masquée (Web & iOS) et injecte la valeur uniquement côté serveur via `$<name>` (format libre, `ZHERMEX_*` réservé à la config globale) dans `terminal` / `execute_code` pour le run courant (jamais exposée au LLM ni persistée en base, effacée à la fin du run). |
| `secret_manage` | `action` (`list` \| `search` \| `load` \| `set` \| `delete`), `query?`, `name?`, `env_name?`, `from_run_secret?`, `value?`, `description?` | Gère le coffre de secrets persistant du profil (`builtin` AES-256-GCM ou `openbao` KV v2) : liste/recherche par nom et description (`custom_metadata.description` sur OpenBao), charge un secret dans `$<env_name>` sans l'exposer au LLM, enregistre (ou met à jour la description seule) ou supprime. |

## Exécution parallèle & Streaming UI
- **Appels parallèles** : lorsqu'un modèle émet plusieurs `tool_calls` dans un même tour, Zhermex les exécute en parallèle par vagues (sans plafond artificiel de concurrence) tout en préservant l'ordre original des `tool_result` renvoyés au LLM. Les outils qui mutent un état global du profil (`config_patch`, `mcp_reload`, `memory_write`, `skill_manage`, `session_manage`, `request_secret`, `secret_manage`) jouent le rôle de barrières séquentielles pour éviter toute course.
- **Streaming & UI** : chaque appel d'outil émet des événements séquencés `tool_started`, `tool_output` (batché 80ms) et `tool_finished` (corrélés par `tool_call_id`), persistés dans `run_events` et affichés dans la webapp via les composants shadcn/ui AI Elements `Trace` + `CodeBlock` (**repliés par défaut**).
