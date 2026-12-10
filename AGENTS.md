# AGENTS.md — Zhermex Project Guidelines

Guide de référence pour tout agent travaillant sur **Zhermex** (réécriture Rust légère, performante et modulaire de Hermes Agent avec webapp embarquée).

---

## 1. Vue d'ensemble & Documentation (Bases de connaissances)

- **Objectif** : binaire Rust autonome (webapp embarquée via `rust-embed`, SQLite embarqué WAL + FTS5), pas de bots messagerie (Telegram/Discord/etc.), pas de navigateur embarqué (délégué aux MCP ex: `bladebro`).
- **Séparation claire des deux bases de connaissances** :
  - **[`wiki/`](./wiki/) — Fonctionnel & Utilisateurs** : wiki public Fumadocs bilingue EN/FR + référence OpenAPI 3.1. Sert à comprendre **le fonctionnel** (parcours, features, configuration, installation, usages web/desktop/mobile) et s'adresse aux **utilisateurs** comme à l'agent.
  - **[`docs/`](./docs/) — Technique, Dev & Agent** : documentation d'ingénierie interne (`README.md`, `ARCHITECTURE.md`, `API.md`, `CONFIG.md`, `OBSERVABILITY.md`, `TOOLS.md`, `DEPLOYMENT.md`). Sert à comprendre **le technique** (crates, schémas SQLite, streaming/SSE, observabilité, invariants internes) et s'adresse aux **développeurs et à l'agent**.
- **Consulter avant d'agir (obligatoire)** :
  - Avant d'explorer le codebase à l'aveugle, de concevoir une feature, de déboguer ou de répondre à une question sur Zhermex, **consulter d'abord** [`wiki/content/docs/zhermex/`](./wiki/content/docs/zhermex/) (+ [`wiki/openapi.json`](./wiki/openapi.json)) pour le **fonctionnel**, et [`docs/`](./docs/) pour le **technique**.
  - En cas de divergence entre la documentation et le code source, **le code fait foi** et l'agent doit immédiatement corriger `wiki/` et/ou `docs/` dans la foulée pour éviter toute dérive.
- **Maintenir `wiki/` et `docs/` à jour (obligatoire à chaque changement)** :
  - **Une feature n'est pas terminée tant que la doc impactée n'est pas à jour** (dans le même travail) :
    - **Côté fonctionnel / utilisateur (`wiki/`)** : tout ajout, modification ou suppression de fonctionnalité, clé de config YAML, variable d'environnement, commande CLI, outil/MCP, parcours web/desktop/mobile ou route/schéma HTTP **DOIT** être reflété dans `wiki/`.
      - **Parité bilingue EN + FR stricte** : chaque page de `wiki/content/docs/zhermex/` est maintenue en paire `.mdx` (anglais) et `.fr.mdx` (français), ainsi que les fichiers de navigation `meta.json` et `meta.fr.json`. Toujours mettre à jour **les deux langues** ensemble.
      - **Spec OpenAPI synchronisée** : dès qu'une route ou un schéma HTTP de `zhermex-server` évolue, régénérer `wiki/openapi.json` via `just openapi`.
      - **Qualité & conventions Fumadocs** : valider toute édition du wiki avec `just wiki-check` (et `just wiki-build` lors d'ajouts/restructurations de pages) et suivre [wiki/AGENTS.md](./wiki/AGENTS.md) pour les conventions Fumadocs / Next.js.
    - **Côté technique / dev & agent (`docs/`)** : tout changement d'architecture, de crate, de schéma SQLite, de protocole SSE/API interne, d'observabilité/logs/OTel, d'outils natifs ou de déploiement **DOIT** être reflété dans les guides correspondants de [`docs/`](./docs/).

---

## 2. Structure du dépôt

```text
zhermex/
├── Cargo.toml                 # Workspace Cargo (Rust edition 2024)
├── Justfile                   # Tâches cross-platform (macOS + NixOS)
├── flake.nix / .envrc         # DevShell NixOS optionnel
├── docs/                      # Base de connaissances technique (dev & agent : ARCHITECTURE, API, CONFIG, OBSERVABILITY, TOOLS, DEPLOYMENT)
├── wiki/                      # Base de connaissances fonctionnelle & wiki public Fumadocs EN/FR (utilisateurs + OpenAPI 3.1)
├── crates/
│   ├── zhermex-core/          # Traits, Config YAML + ${ENV_VAR}, ProfileLayout, ContextBuilder, SessionEvent
│   ├── zhermex-providers/     # LlmProvider (OpenAiCompatProvider SSE + x-opencode-session)
│   ├── zhermex-storage/       # SQLite global.db (Argon2id auth, profiles) + state.db (sessions, runs, events, FTS5, crons)
│   ├── zhermex-tools/         # ToolRegistry, outils natifs, MCP (rmcp), Notifier (Webhook / Bark)
│   ├── zhermex-server/        # Axum API + OpenAPI (utoipa), RunManager détaché, SSE replay, CronEngine, rust-embed
│   └── zhermex-cli/           # Binaire `zhermex` (serve, init, user, profile, openapi)
├── web/                       # Bun + Vite + React 19 + TanStack Router/Query + Tailwind v4 + shadcn/ui (Base UI)
├── desktop/                   # Client desktop Electron
└── mobile/                    # Client mobile iOS (NitroUI)
```

---

## 3. Règles d'architecture backend (Rust)

- **Modularité par traits** : garder les composants (`LlmProvider`, `Tool`, `MemoryStore`, `SearchProvider`, `Notifier`) découplés via les traits de `zhermex-core` et configurables en YAML.
- **Configuration & Secrets** :
  - `config.yaml` (global) + `profiles/<slug>/profile.yaml` (overrides profil).
  - Résoudre `${VAR_NAME}` depuis l'environnement au runtime ; **ne jamais écrire de secret résolu** dans les fichiers YAML ni dans git (`.env` et `.zhermex/` sont gitignorés).
  - Sauvegarde atomique + backup automatique dans `backups/` avant toute mutation de config par l'agent.
- **Exécution 100 % async & déconnexion-proof** :
  - Toute exécution d'agent tourne dans une tâche Tokio détachée via `RunManager` (`POST /messages` répond `202 Accepted`).
  - Persister chaque `SessionEvent` avec un `seq` monotone par session dans `run_events` avant diffusion `broadcast`.
  - Dans `/stream?after_seq=N`, **toujours s'abonner au `broadcast` avant de rejouer SQLite** pour garantir zéro perte et zéro doublon.
- **Auth & Multi-profils** :
  - Authentification `username`/`password` (Argon2id) + tokens opaques SHA-256 (`Cookie HttpOnly` pour Webapp + `Authorization: Bearer` pour iOS/API).
  - Toujours vérifier l'appartenance du profil (`owner_user_id == auth.user.id`) avant tout accès à `state.db` ou aux fichiers du profil.
- **Qualité Rust** : zéro warning `clippy` (`-D warnings`), code formaté (`cargo fmt --all`), tests unitaires & d'intégration à jour pour chaque nouvelle brique.

---

## 4. Conventions Frontend (`web/`)

- **Package manager** : **Bun uniquement** (`bun install`, `bun add`, `bun run build`, `bunx shadcn@latest add ...`). Ne jamais utiliser npm, yarn ou pnpm.
- **Stack** : Vite + React 19 + TypeScript strict + TanStack Router + TanStack Query + Tailwind CSS v4.
- **Design System (shadcn/ui Base UI)** :
  - Preset : `--preset b5cRJK2uw --base base` (`style: "base-nova"`, `baseColor: "stone"`, police `Inter Variable`, `@phosphor-icons/react`).
  - **Base UI uniquement** (`@base-ui/react`) — **ne pas installer Radix UI**.
  - **Phosphor Icons uniquement** (`@phosphor-icons/react`) — **ne pas installer `lucide-react`**.
  - **Logo Zhermex** : `BrainIcon` avec `weight="duotone"`.
  - **UI de Chat / Agent** : **toujours consulter la documentation officielle shadcn/ui AI Elements (`https://ui.shadcn.com/docs/ai-elements`) et Base UI (`https://ui.shadcn.com/docs/components/base/...`) avant d'implémenter une nouvelle fonctionnalité du chat** — un composant officiel existe très probablement déjà (`MessageScroller`, `Message`, `Bubble`, `Trace`, `InputGroup`, `Attachment`, `Sidebar`, `Empty`, `Alert`, `Collapsible`, `Tabs`, `Dialog`, `Command`, etc.). Privilégier systématiquement ces composants officiels plutôt que des implémentations custom. Tous les blocs **thinking** et **tool calls** doivent être **repliés par défaut** (`defaultOpen={false}`), même pendant le streaming.
- **UX & Mobile-first** :
  - Thème 3 modes obligatoire : **`system` (défaut) / `light` / `dark`** avec script anti-FOUC dans `index.html`.
  - Sidebar séparée en 2 zones : **Chat & N dernières sessions** en haut, **Configuration** (`Memory & Soul`, `Skills`, `Crons`, `Settings`) en bas.
  - Ne jamais créer de session vide `"New chat"` en base au clic sur *New chat* (naviguer sur `/`, créer la session à l'envoi du premier message).
  - Mobile / Safari iOS : utiliser `h-dvh` / `min-h-dvh`, `viewport-fit=cover`, `env(safe-area-inset-bottom)`, et `text-base md:text-sm` (`>= 16px` sur mobile) sur tous les `<input>` et `<textarea>` pour éviter le zoom auto Safari.
  - Modales responsives : utiliser systématiquement `ResponsiveDialog` (`web/src/components/ui/responsive-dialog.tsx`) plutôt que `Dialog` seul — rendu en `Dialog` centré sur desktop (`>= 768px`) et en `Drawer` (`@base-ui/react/drawer`) avec swipe handle sur mobile (`< 768px`).

---

## 5. Commandes de développement

> **Toujours utiliser les commandes `just`** (jamais les commandes sous-jacentes en direct) : le Justfile charge et parse le `.env` (`set dotenv-load := true`) avant d'exécuter — lancer `bun`/`cargo`/`xcodebuild` à la main perd ces variables.

Sur NixOS, préfixer par `nix develop --command ...` (ou activer `direnv`). Sur macOS, exécuter `just` directement :

```bash
just dev          # Lance API Rust (8787) + Vite HMR (5173)
just build-web    # Compile web/ -> web/dist (Bun)
just build-debug  # Compile le binaire debug avec web/dist embarqué
just build        # Build complet release (web + binaire Rust)
just check        # cargo fmt --check + clippy -D warnings + oxfmt --check + oxlint + tsc --noEmit
just test         # cargo test --workspace + tsc --noEmit
just fmt          # Formate le workspace Rust + web/ (oxfmt)
just openapi      # Régénère wiki/openapi.json depuis zhermex-server
just wiki-dev     # Lance le serveur dev du wiki Fumadocs (http://localhost:3000/zhermex/en)
just wiki-check   # Vérifie types, lint et formatage du wiki
just wiki-build   # Build statique du wiki Fumadocs dans wiki/out
```

---

## 6. Bump de version (release)

La version de l'app porte `X.Y.Z` et doit rester synchrone partout. Le workflow **Release** (`release.yml`) se déclenche sur push de **tag** (`vX.Y.Z`) et lit la version depuis le tag lui-même. `wiki/package.json` a sa propre version (0.x) — **ne pas le bumper**.

À mettre à jour à chaque bump :

| Fichier | Clé |
| --- | --- |
| `web/package.json` | `version` |
| `desktop/package.json` | `version` (source de `app.getVersion()` → check compat desktop/serveur) |
| `Cargo.toml` | `[workspace.package]` `version` |
| `Cargo.lock` | les 6 crates `zhermex-*` (via `cargo metadata` pour valider) |
| `mobile/ios/Zhermex.xcodeproj/project.pbxproj` | `MARKETING_VERSION` (2 occurrences, Debug + Release). Ne pas toucher à `CURRENT_PROJECT_VERSION` (build number) sans demande |

Commit de bump séparé au format `chore(release): vX.Y.Z`, puis tag annoté `vX.Y.Z` et push de la branche + du tag (`git push origin vX.Y.Z`, jamais `--tags`).

Après un bump : lancer `bun install` (racine — aligne `bun.lock` avec les versions des workspaces ; `mobile/` si son lock diverge) **avant** de committer le bump, sinon un `--frozen-lockfile` en CI échoue sur l'arbre du tag.

**Avant chaque push de tag** : repasse une passe rapide complète — `just mobile-install && just web-install && just fmt && just check && just test` + `docker build --target web-builder .` (le workflow CI ne tourne que sur PR, donc un commit direct sur `main` qui touche le workspace Bun ou le `Dockerfile` peut casser le build Docker de release).

**Dockerfile (`web-builder`)** : garder un checkout Bun *pruned* qui ne copie que `package.json`, `bun.lock`, `patches/` et `web/package.json`. **Ne pas copier** `mobile/package.json`, `desktop/package.json`, `wiki/package.json` ni les `mobile/Modules/*/package.json` — sinon `bun install --frozen-lockfile` exige chaque sous-workspace référencé et casse dès qu'un nouveau module natif mobile est ajouté.

---

## 7. Protocole de vérification (Obligatoire sur chaque feature)

Avant de considérer une feature terminée :
1. **Build & checks** : exécuter `just build-web && just fmt && just check && just test && just build-debug`.
2. **Test navigateur obligatoire avec screenshots** : tester chaque nouvelle feature dans le navigateur (via les outils `preview_*` de T3 Code : desktop + viewport mobile, thèmes light/dark, flux interactif complet et vérification 0 erreur console/réseau), et **toujours sauvegarder (`save: true`) puis inclure des screenshots du résultat** directement dans la réponse finale (`![description](/chemin/absolu/vers/screenshot.png)`). Idem pour toute vérification live sur simulateur/émulateur mobile (`device_screenshot`).
   - Si le navigateur T3 ne peut pas se lancer sur l'hôte courant (ex: bibliothèques système absentes sur NixOS), **signaler clairement le blocage** et exécuter un test end-to-end live complet (HTTP + SSE + persistence) contre le binaire compilé.
3. **Wiki, Documentation & Git (obligatoire)** :
   - **Fonctionnel / utilisateurs (`wiki/`)** : mettre à jour les pages impactées dans `wiki/content/docs/zhermex/` **en EN (`.mdx`) et FR (`.fr.mdx`)** (+ `meta.json` / `meta.fr.json` en cas d'ajout/réorganisation), régénérer `wiki/openapi.json` via `just openapi` si l'API HTTP a évolué, puis valider avec `just wiki-check` (et `just wiki-build` si des pages MDX ou la navigation ont changé).
   - **Technique / dev & agent (`docs/`)** : mettre à jour les guides impactés (`README.md`, `ARCHITECTURE.md`, `CONFIG.md`, `API.md`, `OBSERVABILITY.md`, `TOOLS.md`, `DEPLOYMENT.md`) dès que l'architecture, les schémas, l'observabilité ou les contrats techniques évoluent.
   - Faire un commit clair et pousser quand demandé.
