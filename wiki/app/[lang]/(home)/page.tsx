import {
  BrainIcon,
  ClockCountdownIcon,
  CpuIcon,
  DeviceMobileIcon,
  PlugsConnectedIcon,
  ShieldCheckIcon,
  WavesIcon,
} from '@phosphor-icons/react/ssr';
import { Card, Cards } from 'fumadocs-ui/components/card';
import Link from 'next/link';

import { i18n } from '@/lib/i18n';

export const metadata = {
  title: 'Zhermex Docs',
  description:
    'Lightweight, modular, async-first personal AI agent in Rust with embedded webapp, resilient SSE streaming, MCP tools, crons, and native mobile app.',
};

const content = {
  en: {
    subtitle:
      'Lightweight, modular, async-first personal AI agent written in Rust with an embedded React webapp, resilient SSE streaming, MCP tools, crons, and a native mobile client.',
    ctaPrimary: 'Explore Documentation',
    ctaApi: 'API Reference',
    features: [
      {
        icon: CpuIcon,
        title: 'Single autonomous binary',
        description:
          'Embedded webapp via rust-embed and SQLite WAL + FTS5 — no external database or heavy runtime required',
      },
      {
        icon: WavesIcon,
        title: 'Disconnected & resumable SSE',
        description:
          'Agent runs execute in detached Tokio tasks; close the tab or lose network and replay from after_seq with zero loss',
      },
      {
        icon: PlugsConnectedIcon,
        title: 'Native tools & MCP',
        description:
          'Built-in Rust filesystem, ripgrep search, terminal, Python (uv), memory, skills, web search, and stdio / HTTP MCP servers',
      },
      {
        icon: ClockCountdownIcon,
        title: 'Prompt & script crons',
        description:
          'Timezone-aware scheduling with 0-token shell scripts, preflight checks, and Bark / webhook push notifications',
      },
      {
        icon: ShieldCheckIcon,
        title: 'Auth & isolated profiles',
        description:
          'Argon2id authentication with HttpOnly cookies or Bearer tokens and fully isolated per-user profiles on disk',
      },
      {
        icon: DeviceMobileIcon,
        title: 'Webapp & native mobile',
        description:
          'Responsive embedded web UI plus a native iOS/Android client built with NitroUI and Keychain auth',
      },
    ],
  },
  fr: {
    subtitle:
      'Agent IA personnel léger, modulaire et asynchrone écrit en Rust avec webapp embarquée, streaming SSE résilient, outils MCP, crons et client mobile natif.',
    ctaPrimary: 'Explorer la documentation',
    ctaApi: 'Référence API',
    features: [
      {
        icon: CpuIcon,
        title: 'Binaire unique autonome',
        description:
          'Webapp embarquée via rust-embed et SQLite WAL + FTS5 — aucune base externe ni runtime lourd requis',
      },
      {
        icon: WavesIcon,
        title: 'SSE déconnexion-proof',
        description:
          'Exécution détachée dans Tokio ; fermez l’onglet ou perdez le réseau et reprenez via after_seq sans rien perdre',
      },
      {
        icon: PlugsConnectedIcon,
        title: 'Outils natifs & MCP',
        description:
          'Fichiers Rust, recherche ripgrep, terminal, Python (uv), mémoire, skills, recherche web et serveurs MCP stdio / HTTP',
      },
      {
        icon: ClockCountdownIcon,
        title: 'Crons prompt & script',
        description:
          'Planification avec fuseaux horaires, scripts 0 token, vérifications preflight et notifications Bark / webhook',
      },
      {
        icon: ShieldCheckIcon,
        title: 'Auth & profils isolés',
        description:
          'Authentification Argon2id par cookie HttpOnly ou Bearer token et profils isolés par utilisateur sur disque',
      },
      {
        icon: DeviceMobileIcon,
        title: 'Webapp & mobile natif',
        description:
          'Interface web responsive embarquée complétée par une app mobile native iOS/Android construite avec NitroUI',
      },
    ],
  },
} satisfies Record<(typeof i18n.languages)[number], unknown>;

export default async function HomePage({ params }: PageProps<'/[lang]'>) {
  const { lang } = await params;
  const { subtitle, ctaPrimary, ctaApi, features } =
    content[(lang as keyof typeof content) ?? 'en'] ?? content.en;

  return (
    <div className="flex flex-1 flex-col justify-center">
      <div className="container mx-auto max-w-5xl space-y-10 px-4 py-16">
        <div className="space-y-4 text-center">
          <div className="mx-auto inline-flex size-14 items-center justify-center rounded-2xl border border-fd-border bg-fd-card shadow-sm">
            <BrainIcon className="size-8 text-fd-primary" weight="duotone" />
          </div>
          <h1 className="text-4xl font-bold tracking-tight md:text-5xl">Zhermex</h1>
          <p className="mx-auto max-w-2xl text-lg text-fd-muted-foreground">{subtitle}</p>
        </div>

        <Cards className="grid-cols-1 md:grid-cols-2 lg:grid-cols-3">
          {features.map((feature) => (
            <Card
              key={feature.title}
              icon={<feature.icon className="text-fd-primary" weight="duotone" />}
              title={<span className="text-fd-foreground">{feature.title}</span>}
              description={feature.description}
              className="border-fd-border bg-fd-card transition-all duration-300 hover:border-fd-primary/50 hover:bg-fd-accent"
            />
          ))}
        </Cards>

        <div className="flex flex-wrap items-center justify-center gap-3">
          <Link
            href={`/${lang}/docs/zhermex`}
            className="rounded-full bg-fd-primary px-6 py-3 font-medium text-fd-primary-foreground transition-opacity hover:opacity-90"
          >
            {ctaPrimary}
          </Link>
          <Link
            href={`/${lang}/docs/openapi/system/health`}
            className="rounded-full border border-fd-border bg-fd-card px-6 py-3 font-medium text-fd-foreground transition-colors hover:bg-fd-accent"
          >
            {ctaApi}
          </Link>
        </div>
      </div>
    </div>
  );
}

export function generateStaticParams() {
  return i18n.languages.map((lang) => ({ lang }));
}
