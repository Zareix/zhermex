import {
  ArrowSquareOutIcon,
  ArrowsOutSimpleIcon,
  GlobeIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react"
import { cn } from "cn"
import { useMemo, useState } from "react"

import { Button } from "@/components/ui/button"
import {
  CodeBlock,
  CodeBlockActions,
  CodeBlockCopyButton,
  CodeBlockHeader,
  CodeBlockTitle,
} from "@/components/ui/code-block"
import {
  ResponsiveDialog,
  ResponsiveDialogContent,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
} from "@/components/ui/responsive-dialog"

function parseSafeHttpUrl(raw: string): { href: string; label: string } | null {
  try {
    const parsed = new URL(raw)
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return null
    if (!parsed.hostname) return null
    const path = parsed.pathname === "/" ? "" : parsed.pathname
    return {
      href: parsed.toString(),
      label: `${parsed.host}${path}`,
    }
  } catch {
    return null
  }
}

/**
 * Renders an external `MEDIA:<url>` directive as an inline interactive iframe
 * with open-in-new-tab, copy URL, and fullscreen modal controls.
 */
export function EmbedUrlBlock({
  url,
  tall = false,
  className,
}: {
  url: string
  tall?: boolean
  className?: string
}) {
  const [fullscreen, setFullscreen] = useState(false)
  const parsed = useMemo(() => parseSafeHttpUrl(url), [url])

  if (!parsed) {
    return (
      <div className="flex items-start gap-2 rounded-lg border border-destructive/40 bg-destructive/5 px-3 py-2 text-xs text-destructive">
        <WarningCircleIcon className="mt-0.5 size-3.5 shrink-0" />
        <span className="min-w-0 break-all">Unsupported embed URL: {url}</span>
      </div>
    )
  }

  return (
    <>
      <CodeBlock size="sm" className={cn("w-full", className)}>
        <CodeBlockHeader className="border-b border-border/60 bg-muted/30 pb-2">
          <CodeBlockTitle className="flex min-w-0 items-center gap-1.5">
            <GlobeIcon className="size-3.5 shrink-0 text-muted-foreground" />
            <span className="truncate" title={parsed.href}>
              {parsed.label}
            </span>
          </CodeBlockTitle>
          <CodeBlockActions>
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              aria-label="Expand embedded page"
              title="Expand"
              onClick={() => setFullscreen(true)}
            >
              <ArrowsOutSimpleIcon />
            </Button>
            <Button
              variant="ghost"
              size="icon-xs"
              render={<a href={parsed.href} target="_blank" rel="noopener noreferrer" />}
              aria-label={`Open ${parsed.label} in new tab`}
              title="Open in new tab"
            >
              <ArrowSquareOutIcon />
            </Button>
            <CodeBlockCopyButton value={parsed.href} />
          </CodeBlockActions>
        </CodeBlockHeader>

        <iframe
          src={parsed.href}
          title={parsed.label}
          sandbox="allow-scripts allow-same-origin allow-forms allow-popups allow-popups-to-escape-sandbox"
          referrerPolicy="no-referrer"
          loading="lazy"
          className={cn(
            "block w-full border-0 bg-white",
            tall ? "h-[70dvh] min-h-[480px]" : "h-[460px]",
          )}
        />
      </CodeBlock>

      <ResponsiveDialog open={fullscreen} onOpenChange={setFullscreen}>
        <ResponsiveDialogContent className="sm:max-w-5xl">
          <ResponsiveDialogHeader className="flex-row items-center justify-between gap-2 pe-8">
            <ResponsiveDialogTitle className="flex min-w-0 items-center gap-2 text-sm">
              <GlobeIcon className="size-4 shrink-0 text-muted-foreground" />
              <span className="truncate">{parsed.label}</span>
            </ResponsiveDialogTitle>
            <Button
              variant="outline"
              size="xs"
              render={<a href={parsed.href} target="_blank" rel="noopener noreferrer" />}
            >
              <ArrowSquareOutIcon className="size-3.5" />
              Open
            </Button>
          </ResponsiveDialogHeader>
          <iframe
            src={parsed.href}
            title={parsed.label}
            sandbox="allow-scripts allow-same-origin allow-forms allow-popups allow-popups-to-escape-sandbox"
            referrerPolicy="no-referrer"
            className="h-[78dvh] w-full rounded-lg border border-border bg-white"
          />
        </ResponsiveDialogContent>
      </ResponsiveDialog>
    </>
  )
}
