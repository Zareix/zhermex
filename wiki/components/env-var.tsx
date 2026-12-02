'use client';

import { PreviewCard } from '@base-ui/react/preview-card';

import { formatDescription } from '@/lib/format-description';
import { envVars } from '@/lib/shared';

export function EnvVar({ name }: { name: keyof typeof envVars }) {
  const info = envVars[name];

  return (
    <PreviewCard.Root>
      <PreviewCard.Trigger
        render={<code />}
        className="cursor-help underline decoration-dotted underline-offset-4"
      >
        {name}
      </PreviewCard.Trigger>
      <PreviewCard.Portal>
        <PreviewCard.Positioner sideOffset={8} align="start">
          <PreviewCard.Popup className="z-50 max-w-xs origin-(--transform-origin) rounded-xl border bg-fd-popover/85 p-3 text-sm text-fd-popover-foreground shadow-lg backdrop-blur-lg focus-visible:outline-none data-closed:animate-fd-popover-out data-open:animate-fd-popover-in">
            <div className="flex items-center gap-2">
              <p className="font-mono text-xs font-medium text-fd-foreground">{name}</p>
              {info.required && (
                <span className="rounded-full bg-fd-primary/10 px-1.5 py-0.5 text-[10px] font-medium text-fd-primary">
                  Required
                </span>
              )}
            </div>
            <p className="mt-1.5 text-fd-muted-foreground">{formatDescription(info.description)}</p>
            {(info.default || info.dockerDefault) && (
              <dl className="mt-2 space-y-0.5 border-t pt-2 text-xs">
                {info.default && (
                  <div className="flex gap-1.5">
                    <dt className="text-fd-muted-foreground">Default:</dt>
                    <dd>
                      <code>{info.default}</code>
                    </dd>
                  </div>
                )}
                {info.dockerDefault && info.dockerDefault !== info.default && (
                  <div className="flex gap-1.5">
                    <dt className="text-fd-muted-foreground">Docker:</dt>
                    <dd>
                      <code>{info.dockerDefault}</code>
                    </dd>
                  </div>
                )}
              </dl>
            )}
          </PreviewCard.Popup>
        </PreviewCard.Positioner>
      </PreviewCard.Portal>
    </PreviewCard.Root>
  );
}
