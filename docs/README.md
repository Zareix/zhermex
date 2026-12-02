# Documentation Zhermex

Bienvenue dans la documentation locale de **Zhermex** — une réécriture Rust légère, performante et modulaire de **Hermes Agent**.

Cette documentation est structurée pour servir à la fois de :
- **référence d'architecture et de développement** (conçue pour devenir un wiki),
- **base de connaissance lisible directement par l'agent** (auto-documentation de sa propre config, de ses outils et de ses conventions).

## Sommaire

| Document | Contenu |
| :--- | :--- |
| [ARCHITECTURE.md](./ARCHITECTURE.md) | Architecture globale, crates Rust, streaming résilient, auth & profils, schémas SQLite, API REST/SSE, outils, crons et webapp embarquée. |
| [ROADMAP.md](./ROADMAP.md) | Découpage par phases (Phase 0 → Phase 4), livrables et suivi d'avancement. |

### Pages prévues au fil de l'implémentation
- `CONFIG.md` — Référence exhaustive de `config.yaml`, `profile.yaml` et des variables d'environnement.
- `TOOLS.md` — Spécification détaillée des outils natifs et de l'intégration MCP (`donsetch`, `bladebro`, etc.).
- `API.md` — Guide d'intégration API/SSE pour la webapp et le futur client iOS.
- `DEPLOYMENT.md` — Déploiement NixOS (systemd), macOS et reverse proxy / Tailscale.
