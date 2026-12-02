import {
  BookOpenIcon,
  BrainIcon,
  ClockCountdownIcon,
  CodeIcon,
  DeviceMobileIcon,
  DownloadSimpleIcon,
  FileCodeIcon,
  HouseIcon,
  KeyIcon,
  ShieldCheckIcon,
  SlidersHorizontalIcon,
  SparkleIcon,
  StackIcon,
  WavesIcon,
  WrenchIcon,
} from '@phosphor-icons/react/ssr';
import { llms, loader } from 'fumadocs-core/source';
import type { StaticSource } from 'fumadocs-core/source';
import { metaSchema, pageSchema } from 'fumadocs-core/source/schema';
import { defineDocs } from 'fumadocs-mdx/macro';
import { createElement, type ComponentType } from 'react';

import { i18n } from './i18n';
import { openapi } from './openapi';
import { basePath, docsRoute } from './shared';

const sidebarIcons: Record<string, ComponentType<{ weight?: 'duotone' }>> = {
  BookOpen: BookOpenIcon,
  Brain: BrainIcon,
  ClockCountdown: ClockCountdownIcon,
  Code: CodeIcon,
  DeviceMobile: DeviceMobileIcon,
  DownloadSimple: DownloadSimpleIcon,
  FileCode: FileCodeIcon,
  House: HouseIcon,
  Key: KeyIcon,
  ShieldCheck: ShieldCheckIcon,
  SlidersHorizontal: SlidersHorizontalIcon,
  Sparkle: SparkleIcon,
  Stack: StackIcon,
  Waves: WavesIcon,
  Wrench: WrenchIcon,
};

const docs = defineDocs({
  dir: 'content/docs',
  docs: {
    schema: pageSchema,
    postprocess: {
      includeProcessedMarkdown: true,
    },
  },
  meta: {
    schema: metaSchema,
  },
});

const rawDocsSource = docs.toFumadocsSource();
type DocsFiles = (typeof rawDocsSource)['files'];
type DocsPageData = Extract<DocsFiles[number], { type: 'page' }>['data'];
type DocsMetaData = Extract<DocsFiles[number], { type: 'meta' }>['data'];

const docsSource: StaticSource<{
  pageData: DocsPageData;
  metaData: DocsMetaData;
}> = rawDocsSource;

function groupOpenApiOperation(path: string): string {
  const segment = path.split('/').filter(Boolean)[2] ?? 'system';
  switch (segment) {
    case 'health':
      return 'system';
    case 'runs':
      return 'sessions';
    case 'providers':
    case 'notify':
      return 'config';
    default:
      return segment;
  }
}

export const source = loader(
  {
    docs: docsSource,
    openapi: await openapi.staticSource({
      baseDir: 'openapi/(generated)',
      groupBy: (entry) =>
        entry.type === 'operation' ? groupOpenApiOperation(entry.item.path) : 'webhooks',
    }),
  },
  {
    i18n,
    baseUrl: docsRoute,
    icon(icon) {
      if (!icon) return;
      const IconComponent = sidebarIcons[icon];
      if (IconComponent) {
        return createElement(IconComponent, { weight: 'duotone' });
      }
    },
    plugins: [openapi.loaderPlugin()],
  },
);

export const docsLlms = llms(source, {
  renderPage: async (page) => {
    if (page.type === 'openapi') {
      return `# ${page.data.title} (${page.url})\n\n\`\`\`json\n${JSON.stringify(page.data.getSchema().bundled, null, 2)}\n\`\`\``;
    }

    return `# ${page.data.title} (${page.url})

${await page.data.getText('processed')}`;
  },
  renderUrl: (item) =>
    /^\/.*\.(md|txt)$/.test(item.url)
      ? `${basePath}/llms.mdx${item.url}`
      : `${basePath}${item.url}`,
});
