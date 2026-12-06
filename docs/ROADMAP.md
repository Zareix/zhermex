# Zhermex — Feuille de Route

Suivi incrémental de l'implémentation. Chaque phase vise un état compilable, testable et utilisable de bout en bout.

---

## Phase 0 — Socle, Auth & Pipeline de build

**Objectif** : repo prêt à dev sur NixOS et macOS, serveur Rust qui démarre avec auth user/password, profil isolé `default` initialisé automatiquement, et webapp Bun/React embarquée.

- [x] `Justfile` cross-platform (dev, build, build-web, test, check, fmt, clean) + `flake.nix` devShell optionnel NixOS.
- [x] Workspace Cargo (`zhermex-core`, `zhermex-providers`, `zhermex-storage`, `zhermex-tools`, `zhermex-server`, `zhermex-cli`).
- [x] Chargement `config.yaml` + `profile.yaml` avec interpolation `${ENV_VAR}` et valeurs par défaut.
- [x] `zhermex-storage` : `global.db` (`users`, `auth_sessions`, `profiles`) + `state.db` par profil (`sessions`, `messages`, `messages_fts`, `runs`, `run_events`, `crons`, `cron_runs`).
- [x] `ProfileManager` : création automatique de `$ZHERMEX_HOME/profiles/<slug>/` (`SOUL.md`, `MEMORY.md`, `USER.md`, `skills/`, `workspace/`, `profile.yaml`, `state.db`).
- [x] Auth Argon2id + sessions opaques (Cookie `HttpOnly` + `Authorization: Bearer`) : `/auth/status`, `/auth/setup`, `/auth/login`, `/auth/logout`, `/auth/me`, `/auth/tokens`.
- [x] CLI `zhermex` : `serve`, `init`, `user create`, `profile list/create`.
- [x] Squelette `web/` (Bun + Vite + React + TanStack Router + TanStack Query + Tailwind v4 + shadcn/ui) : écrans Setup/Login + shell principal, embarqué dans le binaire via `rust-embed`.
- [x] Vérification : `cargo test`, `bun run build`, `cargo build` + smoke test CLI/API/SPA embarquée.

---

## Phase 1 — Cœur Agent & Streaming Résilient

**Objectif** : pouvoir discuter avec l'agent dans la webapp en temps réel, fermer l'onglet en plein milieu d'une réponse, revenir et voir la réponse se poursuivre / terminée sans aucune perte.

- [x] `LlmProvider` trait + `OpenAiCompatProvider` (SSE streaming, reasoning/thinking deltas, tool calls incrémentaux, vision/images, usage tokens).
- [x] `ContextBuilder` : assemblage `SOUL.md` + `MEMORY.md` + `USER.md` + index des skills (`name` + `description`) + historique de session.
- [x] `RunManager` & `AgentLoop` : tâche Tokio détachée, `CancellationToken`, persistance `run_events` avec coalescing, diffusion `broadcast`.
- [x] Endpoints sessions & streaming : CRUD sessions, `POST /messages` (202), `GET /stream?after_seq=N` (replay + live + heartbeat), `POST /runs/{id}/cancel`.
- [x] UI Chat temps réel : sidebar sessions avec indicateur "running", rendu markdown streamé (`streamdown` + coloration syntaxique incrémentale `shiki` dans `CodeBlock`), sélecteur de modèle IA (AI Elements `DropdownMenu` + découverte `/models`), bloc thinking repliable, reconnexion SSE automatique avec `after_seq`, bouton Stop.

---

## Phase 2 — Outils Natifs & Auto-Apprentissage

**Objectif** : l'agent dispose de ses outils quotidiens et peut gérer lui-même sa mémoire, ses skills, sa config et envoyer des notifs Bark.

- [x] `ToolRegistry` + boucle multi-tours tool calling dans `AgentLoop` (événements `tool.started`, `tool.output`, `tool.finished`).
- [x] Fichiers : `read_file`, `write_file`, `patch`, `search_files` (ripgrep in-process via `ignore` + `grep-searcher`).
- [x] Exécution : `terminal` (env profil, sortie streamée) et `execute_code` (Python forcé via `uv run python`).
- [x] Auto-gestion :
  - `memory_read` / `memory_write` (`MEMORY.md`, `USER.md`, `SOUL.md` + barre/alerte de taille recommandée non bloquante)
  - `skill_view` / `skill_manage` (format `SKILL.md` compatible `agentskills.io`, catégories en sous-dossiers : `skills/<catégorie>/<slug>/SKILL.md`, résolution par slug complet ou nom court unique)
  - `session_search` (FTS5) + `session_read`
  - `config_read` / `config_patch` (validation schéma + backup `backups/` + hot-reload)
- [x] Multimodal, Web & Notifications :
  - `web_fetch` (`builtin` | `command` | `none`) & `web_search` (`builtin` | `http` | `command` | `none`) modulaires, configurables dans `/settings/web`
  - `vision_analyze` (appel `vision_model` sur fichier local / URL)
  - `Notifier` trait + `WebhookNotifier` (templating JSON compatible **Bark**) + outil `notify` + hook `on_long_run_secs`.
- [x] Webapp : affichage riche des tool calls dans le chat (`Trace` + `CodeBlock` repliés par défaut), recherche globale FTS5, pages `/memory`, `/skills`, `/settings` (formulaires structurés TanStack Form + shadcn Base UI + onglet Raw YAML).
- [x] Mise à jour doc : `docs/CONFIG.md` et `docs/TOOLS.md`.

---

## Phase 3 — MCP & Moteur Cron

**Objectif** : parité fonctionnelle avec ton usage Hermes (`donsetch`, `bladebro`, crons `prompt` & `script`).

- [x] `McpClientManager` via `rmcp` (`stdio` + `Streamable HTTP`) : découverte dynamique, préfixage `mcp__<server>__*`, hot-reload déclenchable par l'agent (`mcp_reload`) ou l'API (`/mcp/reload`).
- [x] `CronEngine` : planification `croner` + timezones (`chrono-tz`), crons `script` (0 token) et `prompt` (skills pré-chargés + `preflight` anti-gaspillage de tokens), historique `cron_runs`, notifications Bark (`never`, `on_error`, `on_output`, `always`).
- [x] Outil `cron_manage` + endpoints REST `/crons` et `/mcp`.
- [x] Webapp : page `/crons` (création, pause/resume, Run now, logs) + statut/reload MCP dans `/settings` (onglet MCP).

---

## Phase 4 — Finition, iOS/Nitro UI-Ready & Packaging

**Objectif** : robustesse long terme, multi-profils complet en UI, contrat API prêt pour le futur client iOS ([Nitro UI](https://nitro-ui.com)) et déploiement propre.

- [x] Compaction automatique des sessions longues (résumé structuré `summary` + `summary_through_message_id` sur la session, événement SSE `context_compacted`, et endpoint manuel `POST /api/v1/sessions/{id}/compact`).
- [x] Génération & validation `/api/v1/openapi.json` (`utoipa`) + doc `docs/API.md` (prêt pour génération de client TypeScript pour le futur client iOS **[Nitro UI](https://nitro-ui.com)**).
- [x] Switcher multi-profils dans la Webapp (`ProfileSwitcher` + header `X-Zhermex-Profile` / query `?profile=` + création de profils) + gestion des tokens API personnels (pour app iOS).
- [x] Packaging & déploiement (CI GitHub Actions `.github/workflows/ci.yml` + `release.yml` via `zareix/gh-actions`) : `Dockerfile` multi-stage avec cache BuildKit, image GHCR multi-arch + binaires Rust autonomes (`linux-x86_64`, `linux-aarch64`, `macos-arm64` + `.sha256`) attachés à la Release sur tags `v*`, `compose.yaml`, doc `docs/DEPLOYMENT.md`.
- [x] Entrypoint privilégié opt-in (`ZHERMEX_APT_PACKAGES` / `ZHERMEX_APT_PACKAGES_FILE`) : installation de paquets Debian au démarrage pour les MCP nécessitant des binaires système (ex: `chromium` pour `bladebro`), puis abandon des privilèges vers l'UID 1000 avant de lancer le serveur.
- [x] Tooling frontend : `oxlint` (lint) + `oxfmt` (format) dans `web/` (`bun run lint`, `bun run format`, `.oxlintrc.json` + `.oxfmtrc.json`), intégrés à `just check` / `just fmt` et au job CI `frontend-lint`.
- [x] Wiki public Fumadocs (`wiki/`) : export statique Next.js + `@fumadocs/base-ui` + `@phosphor-icons/react`, i18n EN/FR, recherche statique Orama, `llms.txt` / `llms-full.txt`, référence OpenAPI 3.1 générée via `zhermex openapi` (`just openapi`), et déploiement GitHub Pages (`.github/workflows/wiki-deploy.yaml`).

---

## Phase 5 — Client Mobile Natif ([Nitro UI](https://nitro-ui.com))

**Objectif** : application mobile native iOS/Android dans `mobile/` construite avec **NitroUI** (`0.3.0`), React 19 + TypeScript, Liquid Glass iOS et MMKV, connectée à l'API REST/SSE Zhermex.

- [x] Initialisation du projet NitroUI `0.3.0` dans `mobile/` (`ios/` + `android/` versionnés, `nitro-ui-renderer`, `nitro-ui-navigation`, `nitro-ui-glass`, `nitro-mmkv`), vérification `nitro-ui upgrade --json`, `typecheck`, et premier build simulateur iOS.
- [x] Authentification Bearer (username/password + token personnel) + stockage sécurisé via module natif Nitro Keychain (`mobile/Modules/Keychain`, `Security` framework iOS) + sélection de profil (`X-Zhermex-Profile`).
- [x] Liste des sessions (`List` / `UICollectionView` groupé par date + pull-to-refresh + recherche FTS5 + filtre crons + sheet natif Renommer/Compacter/Supprimer) + Chat temps réel (`List` ancré en bas, composer flottant Liquid Glass multi-lignes auto-extensible, rendu Markdown GFM natif via `remend` + `marked.lexer()` + `SelectableText` riche avec `runs` attribués iOS/Android, coloration syntaxique `prismjs`, scroll horizontal natif `Modules/HorizontalScroll`, bouton Copy via `Modules/Clipboard`, tables GFM, listes imbriquées & task lists, blockquotes imbriqués et liens cliquables, sélecteur de modèle dynamique, streaming SSE résilient `after_seq`, traces thinking & tool calls repliées par défaut, cancel).
- [x] Onglet dédié **Crons** (`CronsList`, `CronDetail` avec Run now / Pause-Resume / historique `cron_runs`, `CronEditor` modal `prompt` & `script`) + **Settings** avec sous-navigation native (`Memory & Soul`, `Skills`, `MCP Servers`, `Notifications & Web`, `Config YAML`, `Profiles`, `API Tokens`).
- [x] Raccourcis iOS natifs (`AppIntents` : `Demander à Zhermex` synchrone via SSE, `Nouveau chat Zhermex`, `Ouvrir une session Zhermex`, `AppShortcutsProvider` Siri/Spotlight + sélecteurs dynamiques profils/sessions) et deep-links `zhermex://` (`zhermex://new`, `zhermex://session/<id>`, réutilisables par les notifications Bark) via le module Nitro `Modules/DeepLink`.
- [x] Observabilité complète : corrélation HTTP `X-Request-Id`, spans & logs structurés de cycle de vie (`run.started`/`run.finished`, `llm.turn.completed` avec TTFT, `tool.executed`, `mcp.*`, `cron.completed`), export OpenTelemetry OTLP opt-in (`http_protobuf`/`grpc`) aux conventions GenAI (`agent.run` → `gen_ai.chat`, `execute_tool`, `context.compact`, `cron.run`, `capture_content: false` par défaut), analytique SQLite intégrée (`ttft_ms`, `turns_count`, `tool_executions`), endpoints `/api/v1/stats` & `/api/v1/health/details`, onglet Webapp `Usage & Health` + réglages OTLP, et écran mobile lecture seule `Usage & Health`.
- [x] Chronomètre de tour en direct (web + mobile) et durée finale discrète sous le dernier message assistant (`Took 42s` / `Stopped after 12s`), avec `run_completed.duration_ms` authoritative, persistance `runs.duration_ms` (migration SQLite rétro-compatible) et fallback `finished_at - started_at` pour les anciens runs, y compris après reconnexion SSE / reload.
- [x] **Steering d'un run actif (#16)** : `POST /sessions/{id}/steer` (`409` sans run actif), canal mpsc par run, interruption de la génération courante avec commit de la sortie partielle, message utilisateur persisté, reprise du même run ; UI web (Enter = steer, Cmd/Ctrl+Enter = queue) et mobile (tap = steer, menu long-press *Steer now* / *Queue after run*).
- [x] **File d'attente durable (#17)** : table SQLite `queued_messages` (cap 20, 64 KiB/message), `POST /messages` avec `queue: true`, CRUD queue (`GET` / `PATCH` / `DELETE` / `POST` drain), drain automatique après `completed`/`cancelled` avec pause après échec ou crash, événements `message_queued`/`message_dequeued`/`queue_drained`, chips de queue réordonnables (web + mobile) et action « Send queued » quand le drain est en pause.
- [x] **Indicateur d'activité de la sidebar** : `RunManager` expose `RunActivity` (thinking / searching / working / responding / compacting), dérivée des `SessionEvent` au point unique `emit_event`, remontée par `GET /sessions` (`activity`) **et poussée en direct** sur le canal SSE global `GET /api/v1/events` (`SessionActivity`, snapshot initial + dédup au changement) — la sidebar s'abonne en `EventSource` et patch le cache TanStack, plus de polling. L'indicateur visuel est désormais l'avatar bot du profil en état `working` (le [@yogesharc/thinking-orbs](https://www.thinkingorbs.com) initial a été remplacé par les `bot-avatars`).
- [x] **Sessions multi-profils + avatars bots (`bot-avatars`)** : la sidebar web liste **toutes les sessions de tous les profils** (`GET /sessions?all_profiles=true` — fusion des state.db triée par `updated_at`, champ `profile_slug` calculé par l'API), différenciées par l'avatar bot du profil propriétaire ([libraries.dev/bots](https://libraries.dev/bots), MIT, zéro dépendance — session cron = bot endormi, run actif = orb) ; clic sur une session d'un autre profil = bascule automatique du profil actif, fallback cross-profile sur `GET`/`DELETE /sessions/{id}`, et SSE `GET /api/v1/events` fusionné sur tous les profils de l'utilisateur. Sélecteur de profil dans l'input de chat (`ChatProfileSelector`, à côté du sélecteur de modèle) et identité visuelle par profil : colonne `profiles.avatar_json` (JSON `ProfileAvatar` validé côté serveur : bot parmi 18, couleur hex, shading, chapeau, lunettes, casque, nœud papillon, yeux/bouche), picker complet à la création du profil (auto-dérivation déterministe depuis le slug si non customisé). Les bots idle se figent (`paused`) quand le thread a été ouvert depuis sa dernière réponse (tracking `zhermex:last-open:<id>`), s'animent sur activité non lue ; l'indicateur d'activité est l'orb [libraries.dev/orbs](https://libraries.dev/orbs) (les thinking-orbs remplacent l'icône du tool en cours : working/solving/searching/shaping/connecting/breathing par catégorie, `composing` sur le thinking, swap instantané vers l'icône à la fin).
- [x] **Avatars bots + orbs natifs sur mobile iOS** : vend des ports SwiftUI officiels `ThinkingOrbsKit` + `BotAvatarsKit` (MIT, [libraries.dev](https://libraries.dev), non publiés → paquets SPM locaux) et les expose comme vues natives Nitro (`Modules/ThinkingOrb`, `Modules/BotAvatar` — UIKit + `UIHostingController`, stubs Kotlin rejetants) ; sessions mobile = avatar bot du profil (idle/working/sleeping), chat mobile = orb par catégorie sur les tool calls en cours et `composing` sur le thinking. Déploiement iOS 16 → 17 (`@Observable` requis par BotAvatarsKit) + patch post-`prepare` du manifest agrégé (`scripts/patch-nitroapp-ios17.mjs`, le CLI hardcode `.v16`).
- [ ] Upload d'images dans le chat.

---

## Phase 6 — Client Desktop (Electron)

**Objectif** : app desktop légère (`desktop/`) **client uniquement** : elle n'embarque pas le binaire Rust et communique avec un serveur Zhermex local ou distant, exactement comme la webapp ([#18](https://github.com/Zareix/zhermex/issues/18)).

- [x] Shell Electron minimal qui sert la webapp (`web/dist`) via le protocole privé `app://zhermex` (zéro réécriture d'UI) et **proxifie `/api/v1/*`** vers le serveur distant avec le Bearer en process main (le token ne touche jamais le renderer, pas de CORS).
- [x] Onboarding natif (URL du serveur + username/password) : `POST /auth/login` → `POST /auth/tokens` (token durable `desktop`), stocké chiffré via `safeStorage` dans le userData ; bouton "Switch Server…" (⌘,) ; "Sign out" de la webapp = suppression du token local + retour onboarding.
- [x] Mode offline lecture seule : cache requêtes TanStack persisté (`localStorage`, 7 jours) + restauration au boot, `AppShell` tolère un serveur injoignable avec données en cache, bannière "Offline — showing cached data" (statut proxy dédié `599`).
- [x] Helpers dev/E2E opt-in (`ZHERMEX_DESKTOP_USER_DATA`, `ZHERMEX_DESKTOP_SERVER_URL`, `ZHERMEX_DESKTOP_BOOTSTRAP_TOKEN`, `ZHERMEX_DESKTOP_SCREENSHOT`) ; recette `just desktop` (build web + lancement Electron).
- [x] Packaging installateurs (electron-builder : DMG / NSIS / AppImage) + icônes, avec job CI `desktop-build` (build unpacked de fumée) et jobs CD par plateforme dans `release.yml` (DMG arm64, NSIS x64, AppImage x86_64 + SHA-256, signés et notarisés côté macOS via App Store Connect API — [#25](https://github.com/Zareix/zhermex/issues/25)).
- [x] Check de compatibilité version desktop vs serveur ([#25](https://github.com/Zareix/zhermex/issues/25)) : `AppShell` compare `app.getVersion()` (bridge `zhermexDesktop.getVersion`) à la version serveur de `/api/v1/health` (poll 30 s, couvre reconnexion) — écran bloquant si major différent, bannière d'avertissement si minor différent ; badge « desktop vX » distinct du badge version serveur dans la sidebar.
- [x] Auto-update desktop ([#23](https://github.com/Zareix/zhermex/issues/23)) : `electron-updater` (GitHub Releases) dans le shell — check au démarrage puis toutes les 4 h, téléchargement en arrière-plan (`autoDownload`, install auto au prochain quit), bannière `UpdateBanner` empilée au-dessus de la bannière de mismatch (progression %, bouton « Restart to update » via `desktop:install-update`, état poussé par IPC `desktop:update-status` + rattrapage `desktop:get-update-status` au mount). Packaging : `publish: github` → `app-update.yml` embarqué, `artifactName` `zhermex-desktop-<os>-<arch>.<ext>` (les noms référencés par `latest-*.yml`), cible zip mac ajoutée (Squirrel installe depuis le zip), et `release.yml` uploade désormais `latest-*.yml` + `.blockmap` avec les installateurs. Dev/E2E : `ZHERMEX_DESKTOP_FAKE_UPDATE=<version>` simule le cycle available → downloading → downloaded (bannière testable sans release signée) ; `userData` résolu avant `requestSingleInstanceLock` pour que dev et app installée ne se bloquent pas mutuellement.
