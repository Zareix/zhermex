# Documentation Zhermex

Bienvenue dans la documentation locale de **Zhermex** — une réécriture Rust légère, performante et modulaire de **Hermes Agent**.

Cette documentation est structurée pour servir à la fois de :
- **référence d'architecture et de développement** (conçue pour devenir un wiki),
- **base de connaissance lisible directement par l'agent** (auto-documentation de sa propre config, de ses outils et de ses conventions).

## Sommaire

| Document | Contenu |
| :--- | :--- |
| [ARCHITECTURE.md](./ARCHITECTURE.md) | Architecture globale, crates Rust, streaming résilient, auth & profils, schémas SQLite, API REST/SSE, outils, crons et webapp embarquée. |
| [API.md](./API.md) | Guide d'intégration API/SSE, OpenAPI 3.1, multi-profils et génération client TypeScript pour le futur client iOS ([Nitro UI](https://nitro-ui.com)). |
| [CONFIG.md](./CONFIG.md) | Référence de `config.yaml`, `profile.yaml`, interpolation `${ENV_VAR}` et backups automatiques. |
| [OBSERVABILITY.md](./OBSERVABILITY.md) | Catalogue complet des logs structurés, champs de corrélation, spans OpenTelemetry GenAI et règles de redaction. |
| [TOOLS.md](./TOOLS.md) | Catalogue des outils natifs, streaming `ToolOutput` et règles d'affichage. |
| [DEPLOYMENT.md](./DEPLOYMENT.md) | Déploiement en binaire autonome ou conteneur (Docker/GHCR, CI GitHub Actions) et reverse proxy / Tailscale. |
| [../wiki/](../wiki/) | Site wiki public bilingue (EN/FR) basé sur Fumadocs (`@fumadocs/base-ui`, export statique GitHub Pages + référence OpenAPI 3.1 auto-générée). |
| [../AGENTS.md](../AGENTS.md) | Conventions d'ingénierie backend Rust, frontend Bun/Base UI/AI Elements et protocole de vérification. |

## Développement local

En build **debug** (`just dev`, `cargo run`), le serveur provisionne au démarrage un compte de développement `admin` / `password` (profil `admin`) s'il n'existe pas, et accepte ces identifiants même si un utilisateur `admin` existant a un autre mot de passe. Les builds release ne sont pas concernés. Le simulateur mobile pré-remplit ce même couple `admin` / `password` avec `http://localhost:8787`.
