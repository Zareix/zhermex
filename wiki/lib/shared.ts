import { createGetUrl } from 'fumadocs-core/source';

export const appName = 'Zhermex';
export const siteOrigin = 'https://zareix.github.io';
export const basePath = '/zhermex';
export const docsRoute = '/docs';
export const docsImageRoute = '/og/docs';

export const gitConfig = {
  user: 'Zareix',
  repo: 'zhermex',
  branch: 'main',
  directory: 'wiki/',
};

const getImageUrl = createGetUrl(docsImageRoute);

export function getPageImageUrl(page: { slugs: string[]; locale?: string }) {
  const segments = [...page.slugs, 'image.png'];

  return {
    segments,
    url: `${siteOrigin}${basePath}${getImageUrl(segments, page.locale)}`,
  };
}

export interface EnvVarInfo {
  description: string;
  required?: boolean;
  default?: string;
  dockerDefault?: string;
}

export const envVars: Record<string, EnvVarInfo> = {
  ZHERMEX_HOME: {
    description:
      'Root data directory containing `config.yaml`, `global.db`, `backups/`, and isolated `profiles/<slug>/` folders',
    default: '~/.zhermex',
    dockerDefault: '/data',
  },
  ZHERMEX_BIND: {
    description: 'HTTP/SSE listen address (`host:port`), overrides `server.bind` in `config.yaml`',
    default: '127.0.0.1:8787',
    dockerDefault: '0.0.0.0:8787',
  },
  ZHERMEX_LOG: {
    description: 'Tracing log filter directive (e.g. `zhermex=debug,tower_http=info`)',
    default: 'zhermex=info,tower_http=info',
  },
  ZHERMEX_LOG_FORMAT: {
    description:
      'Log output format: `compact` (human-readable) or `json` (structured NDJSON for Loki/Vector/Datadog)',
    default: 'compact',
  },
  ZHERMEX_ADMIN_USER: {
    description:
      'Optional username to automatically bootstrap the first admin account when `global.db` is empty',
  },
  ZHERMEX_ADMIN_PASSWORD: {
    description:
      'Optional password paired with `ZHERMEX_ADMIN_USER` to bootstrap the initial admin account',
  },
  ZHERMEX_TOOLS: {
    description:
      'Space- or comma-separated list of runtimes/CLIs installed automatically on container startup via `mise` (e.g. `bun@latest node@22 jq`)',
  },
  ZHERMEX_MISE_CONFIG: {
    description: 'Custom path to a mounted `mise.toml` file inside the Docker container',
    dockerDefault: '/data/mise.toml',
  },
  OPENROUTER_API_KEY: {
    description:
      'Example provider API key referenced via `${OPENROUTER_API_KEY}` in `config.yaml` (never written in plaintext to YAML)',
  },
  OPENCODE_GO_API_KEY: {
    description:
      'Example OpenCode Go API key referenced via `${OPENCODE_GO_API_KEY}` in `config.yaml`',
  },
  BARK_WEBHOOK_URL: {
    description:
      'Example Bark push notification webhook URL referenced via `${BARK_WEBHOOK_URL}` in `config.yaml`',
  },
};
