import { BrainIcon } from '@phosphor-icons/react/ssr';
import type { BaseLayoutProps } from 'fumadocs-ui/layouts/shared';

import { appName, gitConfig } from '@/lib/shared';

export function baseOptions(lang: string): BaseLayoutProps {
  return {
    nav: {
      title: (
        <span className="inline-flex items-center gap-2 font-semibold">
          <BrainIcon className="size-5 text-fd-primary" weight="duotone" />
          <span>{appName}</span>
        </span>
      ),
      url: `/${lang}`,
    },
    githubUrl: `https://github.com/${gitConfig.user}/${gitConfig.repo}`,
  };
}
