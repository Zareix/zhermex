# Zhermex API & Streaming Guide (Webapp & Client iOS SwiftUI)

Zhermex expose une API REST + SSE versionnée sous `/api/v1` et un schéma **OpenAPI 3.1** vivant généré par `utoipa` à `/api/v1/openapi.json`.

---

## 1. Authentification & Multi-profils

### Authentification
- **Webapp** : cookie `HttpOnly` `zhermex_session` posé par `POST /api/v1/auth/setup` ou `POST /api/v1/auth/login`.
- **Client iOS (SwiftUI) / API / CLI** :
  - Générer un token personnel dans la Webapp (`/settings/tokens`) ou via `POST /api/v1/auth/tokens`.
  - Envoyer `Authorization: Bearer zmx_...` sur chaque requête HTTP et sur le stream SSE.

### Sélection du profil actif
Toutes les routes profil-scopées (`sessions`, `memory`, `skills`, `config`, `mcp`, `crons`) isolent strictement l'accès via `owner_user_id == auth.user.id`.

Pour cibler un profil spécifique (défaut : `user.default_profile_id`) :
- **Header HTTP** *(recommandé sur REST & fetch-stream)* : `X-Zhermex-Profile: <slug>`
- **Query parameter** *(fallback pratique pour `EventSource` natif)* : `?profile=<slug>`

---

## 2. Intégration Client iOS natif (SwiftUI) & Clients externes

Le client iOS natif dans `mobile/` est écrit en **SwiftUI / Swift 6** (cible iOS 26+) et s'appuie sur le package Swift local `mobile/Packages/ZhermexCore` (`ZhermexAPIClient`, `SessionStreamClient`, `KeychainStore`).

### Génération d'un client TypeScript externe depuis `/api/v1/openapi.json`

```bash
bunx openapi-typescript http://localhost:8787/api/v1/openapi.json -o src/api/schema.d.ts
```

Puis utilisation directe avec `openapi-fetch` (ou `fetch` natif) :

```ts
import createClient from "openapi-fetch";
import type { paths } from "./schema";

export const zhermex = createClient<paths>({
  baseUrl: "https://zhermex.example.com",
  headers: {
    Authorization: `Bearer ${token}`,
    "X-Zhermex-Profile": activeProfileSlug,
  },
});
```

### Recommandations spécifiques iOS / Mobile
- Stocker le Bearer token dans le **Keychain iOS** (`KeychainStore` dans `ZhermexCore`, framework `Security`).
- Pour le streaming SSE sur iOS : préférer un `fetch` streaming (ou lecteur SSE avec header `Authorization: Bearer ...` + `X-Zhermex-Profile`) et persister le dernier `seq` reçu par session pour reprendre instantanément avec `?after_seq=<seq>` après mise en arrière-plan iOS.
- En cas de push **Bark** reçu en arrière-plan (fin de run long ou cron), ouvrir directement la session via son `session_id` et lancer `GET /api/v1/sessions/{id}` + `GET /api/v1/sessions/{id}/stream?after_seq=<last_seq>`.

---

## 3. Endpoints principaux (`/api/v1`)

| Groupe | Méthode & Chemin | Description |
| :--- | :--- | :--- |
| **Système** | `GET /health` | Statut et version du binaire (`{ status, version }`). |
| | `GET /health/details` | Santé détaillée authentifiée : runs actifs, connectivité MCP, taille SQLite (`global.db` + `state.db`), prochains crons planifiés et état OTLP/logs. |
| | `GET /stats` (alias `GET /usage`) | Analytique d'usage authentifiée par profil (`?days=30` ou `?from=...&to=...`) : tokens/jour, split Chat vs. Cron, ventilation par modèle (+ coût estimé si `model_pricing` configuré), compteurs de cache (`cached_tokens`, `cache_read_tokens`, `cache_creation_input_tokens`, `cache_hit_rate`), latence & taux d'erreur des outils et serveurs MCP. |
| | `GET /openapi.json` | Spécification OpenAPI 3.1 complète générée par `utoipa`. |
| **Auth** | `GET /auth/status` | Indique `needs_setup`, `authenticated`, `user`, `active_profile`, `code_enabled` (profil actif) et `code_enabled_by_profile` (map `{ slug: bool }` pour tous les profils de l'utilisateur). |
| | `POST /auth/setup` | Création du premier compte admin + profil initial. |
| | `POST /auth/login` · `POST /auth/logout` | Connexion / révocation de session. |
| | `GET /auth/me` | Infos utilisateur + profil actif courant + `code_enabled` + `code_enabled_by_profile`. |
| | `GET /auth/tokens` · `POST /auth/tokens` · `DELETE /auth/tokens/{id}` | Gestion des tokens Bearer longue durée (pour app iOS / scripts). |
| **Profils** | `GET /profiles` · `POST /profiles` | Liste et création de profils isolés (`slug`, `display_name`). |
| **Sessions & Chat** | `GET /sessions?limit=20&include_crons=true` | Liste des sessions récentes (filtre cron optionnel ; exclut les sessions des crons marqués `hide_from_sessions`) + flag `is_running`. |
| | `POST /sessions` | Crée une session (`title?`, `model_override?`). |
| | `GET /sessions/{id}` · `PATCH /sessions/{id}` · `DELETE /sessions/{id}` | Détail (`session`, `estimated_context_tokens`, `messages`, `runs`, `compactions`, `active_run`, `latest_seq`), renommage / changement de modèle, suppression. `runs` liste tous les tours de la session (du plus ancien au plus récent) avec `duration_ms`. `compactions` liste les checkpoints de compaction (`after_message_id`, `through_message_id`, `compacted_messages`, `summary_chars`, `mode`, `created_at`). |
| | `GET /sessions/search?q=...&limit=20` | Recherche full-text SQLite FTS5 sur l'historique du profil. |
| | `POST /sessions/{id}/messages` | Enregistre le message utilisateur (texte + pièces jointes image base64) et démarre un run Tokio détaché (`202 Accepted`). Accepte un champ optionnel `skills: string[]` et détecte aussi les appels natifs `/slug` (ou `/categorie/slug`) dans le message pour précharger les `SKILL.md` complets dans le bloc système mutable `<preloaded_skills>` (plafonné à 64 Kio/skill, 256 Kio total ; un `/token` inconnu reste du texte normal, un nom court ambigu renvoie `400`). Avec `queue: true` (défaut `false`) : si un run est actif, le message (et ses `skills`) est placé dans la file d'attente durable (`202 { queued: true, message_id, position }`) au lieu d'échouer en `409` ; il sera envoyé automatiquement à la fin du run (voir "File d'attente" plus bas). |
| | `POST /sessions/{id}/steer` | **Steering (#16)** : injecte un message utilisateur dans le run actif (`{ content }`), interrompt la génération courante, préserve la sortie partielle et poursuit le même run avec la nouvelle instruction (`202 { run_id, message_id }`). `409` si aucun run actif. |
| | `GET /sessions/{id}/queue` | File d'attente durable de la session (#17), messages ordonnés par `position`. |
| | `PATCH /sessions/{id}/queue/{message_id}` | Réordonne un message en file (`{ position }`, index 0-based). |
| | `DELETE /sessions/{id}/queue/{message_id}` | Retire un message de la file. |
| | `POST /sessions/{id}/queue` | Action « Envoyer la file » : démarre immédiatement un run avec le premier message en file (utilisé après un crash ou un run échoué, quand le drain est en pause). `409` si un run est actif. |
| | `POST /sessions/{id}/compact` | Déclenche manuellement la compaction des anciens messages en résumé structuré (`summary` + `summary_through_message_id`). |
| | `GET /sessions/{id}/stream?after_seq=0` | Flux SSE temps réel avec replay garanti depuis SQLite + live broadcast + heartbeat 15s. |
| | `POST /runs/{id}/cancel` | Annule coopérativement le run en cours (`CancellationToken`). |
| | `POST /runs/{id}/live-activity` | Associe un `activity_push_token` ActivityKit au run actif (profil-scopé, vérifie l'appartenance du profil) ; le serveur envoie ensuite les mises à jour APNs `liveactivity` sur transitions clés et changements de titre (`sessionTitle` dans `content-state`), un `update` alertant puis un `end` (avec `dismissal-date`) à la fin du run. Pour un run déjà terminé, répond `200` avec `registered: false` et `run_status` pour que l'app ferme son activité locale. |
| | `POST /runs/{id}/secrets/{request_id}` | Soumet (`{ value }`) ou annule (`{ cancel: true }`) une demande `request_secret` en attente sur le run actif (profil-scopé, jamais loggé ni persisté). |
| **Secrets** | `GET /secrets?q=...` · `PUT /secrets/{name}` · `DELETE /secrets/{name}` | Liste/filtre les métadonnées (`name`, `description`, jamais les valeurs), crée/met à jour (`{ value?, description? }` — omettre `value` pour n'éditer que la description) et supprime les secrets persistants du profil (`builtin` ou `openbao`). |
| **Mémoire & Skills** | `GET /memory/{target}` · `PUT /memory/{target}` | Lecture/écriture de `memory`, `user` ou `soul`. |
| | `GET /skills` · `GET/PUT/DELETE /skills/{name}` | CRUD complet des skills `agentskills.io`. `{name}` accepte un chemin de catégorie (`devops/dockstack-api`, encodé `%2F` si besoin) ou un nom court unique. |
| | `GET /revisions?kind=memory\|skill&target=...` | Liste les révisions d'une mémoire (`memory`/`user`/`soul`) ou d'un skill (historique le plus récent d'abord, métadonnées `action`, `actor`, `source`, `session_id`, `run_id`, timestamp, taille). |
| | `GET /revision-targets?kind=skill` | Liste les cibles ayant un historique (permet de retrouver un skill supprimé et de le restaurer). |
| | `GET /revisions/{id}` · `GET /revisions/{id}/diff?compare=previous\|current` | Détail d'une révision (fichiers) et diff ligne à ligne par rapport à la révision précédente (`compare=previous`, changements introduits par la révision) ou au fichier courant (`compare=current`, défaut). |
| | `POST /revisions/{id}/restore` | Restaure une révision mémoire ou skill (y compris un skill supprimé et ses fichiers annexes) de façon non destructive : enregistre une nouvelle révision `action: "restored"`, `source: "restore"`. |
| **Config & Modèles** | `GET /config` · `PUT /config` | Lecture/écriture structurée ou YAML (`scope: "profile" \| "global"`) avec backup auto, préservation des secrets masqués et flag `code_enabled`. |
| | `GET /providers/{name}/models` | Découverte dynamique des modèles via `{base_url}/models`. |
| | `POST /notify/test` | Envoie une notification de test via un notifier configuré (APNs iOS natif ou webhook ex: Bark). |
| **Devices iOS (APNs)** | `GET /devices/apns` · `POST /devices/apns` · `DELETE /devices/apns/{token}` | Liste, enregistre/met à jour (`device_token`, `environment` `sandbox`/`production`, `push_to_start_token?`, `label?`) et révoque les appareils iOS APNs de l'utilisateur authentifié. |
| **MCP** | `GET /mcp` · `POST /mcp/reload` | Statut des serveurs MCP (`stdio` / `streamable_http`), outils découverts et hot-reload. |
| **Crons** | `GET /crons` · `POST /crons` · `GET/PATCH/DELETE /crons/{id}` · `POST /crons/{id}/run` | Gestion complète des tâches planifiées (`prompt`, `script` et `code` avec `dry_run`, `max_per_run`), historique `cron_runs` et déclenchement manuel. |
| **Code** | `GET /code/issues?repo=...` | Scanne les dépôts configurés dans `code.repos` et retourne les issues évaluées avec leur historique de lancement. |
| | `POST /code/launch` | Lance (ou simule) une issue (`repo`, `issue_number`, `tier?`, `force?`, `dry_run?`) ; retourne `409 Conflict` si une PR ouverte est déjà liée sans `force: true`. |
| | `POST /code/threads` | Lance (ou simule en `dry_run`) un thread T3 libre sur un dépôt configuré dans `code.repos` (`repo`, `title`, `prompt`, `tier?` défaut `low`, `base_ref?`, `skills?`, `dry_run?`), transmet le prompt tel quel (mentions `$skill` préservées) et persiste dans `code_thread_launches` ; `400` si le dépôt est absent de `code.repos`. |
| | `GET /code/threads?repo=...&limit=50&include_settled=false` | Liste l'historique des threads libres lancés (`code_thread_launches`) enrichis de leur lien `thread_url` T3 Code. Réconcilie l'état T3 des threads `launched` (max 20 par requête) : un thread `settled` (runs terminaux, aucune demande en attente) est persisté en `status=settled` et masqué par défaut ; `include_settled=true` les réinclut. Une erreur T3/thread absent laisse la ligne `launched`. |
| | `GET /code/skills?repo=...&tier=low` | Liste les skills chargées sur le worker T3 (`[{ name, description }]`) via `server.refreshProviders` (ou repli `server.getConfig`) pour alimenter l'autocomplétion `$skill` ; dégrade proprement en liste vide si T3 est injoignable. |
| | `POST /code/run` | Exécute un cycle complet d'orchestration (`dry_run?`, `max_per_run?`, `repo?`, `tier?`). |
| | `POST /code/test` | Teste la connectivité du `CodeTracker` (GitHub) et du `CodeWorker` (T3 Code) — réservé au rôle `admin` (comme `PUT /config` global). |

---

## 4. Protocole de Streaming Résilient (SSE)

1. Le client charge l'état initial via `GET /api/v1/sessions/{id}` qui retourne `messages`, `runs`, `active_run` et `last_seq`.
2. Le client ouvre `GET /api/v1/sessions/{id}/stream?after_seq=<last_seq>`.
3. Côté serveur, l'abonnement au canal `broadcast` a lieu **avant** la requête SQLite `run_events WHERE seq > after_seq`, garantissant **zéro perte et zéro doublon**.
4. Chaque événement SSE contient un payload JSON `SessionEvent` (`seq`, `run_id`, `session_id`, `timestamp`, `type`, ...):
   - `run_started` (`model`)
   - `thinking_delta` (`delta`)
   - `text_delta` (`delta`)
   - `tool_started` (`tool_call_id`, `name`, `arguments`)
   - `tool_output` (`tool_call_id`, `chunk`)
   - `tool_finished` (`tool_call_id`, `content`, `is_error`, `duration_ms?`)
   - `message_committed` (`message_id`, `role`)
   - `context_compacted` (`compacted_messages`, `summary_chars`, `after_message_id?`, `through_message_id?`)
   - `run_completed` (`usage`, `duration_ms?` — durée murale du tour en ms, mesurée par le serveur et persistée sur `runs.duration_ms`)
   - `run_failed` (`error`)
   - `run_cancelled`
   - `run_steered` (`message_id` — un message utilisateur a été injecté dans le run actif)
   - `message_queued` / `message_dequeued` / `queue_drained` (`message_id`, `position` — événements de la file d'attente durable)
   - `secret_requested` (`request_id`, `label`, `description`, `name` — invite masquée `request_secret`, sans valeur)
   - `secret_resolved` (`request_id`, `name`, `status`: `provided` | `cancelled` | `timeout`)

### File d'attente durable (#17)

- Table SQLite `queued_messages` (`id`, `session_id`, `position`, `parts_json`, `skills_json`, `created_at`) par profil ; maximum 20 messages, 64 KiB par message.
- Drain automatique : à l'état terminal `completed` ou `cancelled` d'un run, le premier message en file est retiré atomiquement et un nouveau run démarre dans la même session. Après `run_failed` (ou après un crash du serveur), le drain est **en pause** : la file est conservée et l'utilisateur peut réessayer via un envoi manuel ou `POST /sessions/{id}/queue`.
- Les sessions cron ne sont jamais drainées.

### Steering (#16)

- Un canal par run reçoit les demandes de steer ; la boucle d'exécution les applique aux frontières de tour : si le modèle streame, la génération courante est interrompue, le texte partiel non vide est commité tel quel, le message utilisateur est persisté, puis le run poursuit avec un nouvel appel LLM. Si un outil s'exécute, il termine (v1) et le steer est injecté avant l'appel LLM suivant.
- Plusieurs steers sont appliqués dans l'ordre, chacun comme son propre message utilisateur. `Cmd/Ctrl+Enter` (web) et le menu long-press (mobile) mettent en file au lieu de steérer.

---

## 5. Compaction Automatique

Avant chaque appel LLM de la boucle d'agent, Zhermex calcule la charge de contexte active en s'ancrant en priorité sur le `prompt_tokens` réel renvoyé par le provider sur le dernier message assistant **post-compaction** (plus le delta estimé des messages ajoutés depuis), ou en repli sur l'heuristique (prompt système + résumé + historique actif hors `thinking` + pièces jointes texte inlinées + schémas d'outils).

Quand ce total atteint la limite résolue (`profile.context.compaction_percent` % de la fenêtre modèle, ou `profile.context.compaction_threshold_tokens`, défaut `100 000`) et qu'une coupe sûre existe (en conservant les 6 derniers messages intacts, avec repli progressif sur 4/2/1 sur les historiques courts à gros volume d'outils, sans jamais couper une paire `tool_call` / `tool_result`), Zhermex :
1. résume automatiquement les anciens tours via le modèle actif,
2. persiste `summary` et `summary_through_message_id` sur la session et enregistre un checkpoint dans `session_compactions` (`after_message_id`, `through_message_id`, `mode`) — tous les anciens messages restent dans SQLite et indexés FTS5,
3. émet un événement `context_compacted` et injecte `<conversation_summary>` dans le prompt système des tours suivants.
