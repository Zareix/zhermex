import {
  ArrowsOutSimpleIcon,
  CodeIcon,
  DownloadSimpleIcon,
  EyeIcon,
  FileHtmlIcon,
  SpinnerGapIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react"
import { cn } from "cn"
import { useEffect, useId, useMemo, useRef, useState } from "react"

import { formatBytes } from "@/components/chat/useDraftAttachments"
import { Button } from "@/components/ui/button"
import {
  CodeBlock,
  CodeBlockActions,
  CodeBlockContent,
  CodeBlockCopyButton,
  CodeBlockHeader,
  CodeBlockLine,
  CodeBlockTitle,
} from "@/components/ui/code-block"
import {
  ResponsiveDialog,
  ResponsiveDialogContent,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
} from "@/components/ui/responsive-dialog"
import { useHighlightedCode } from "@/hooks/use-highlighted-code"
import { type ContentPart, getAttachmentUrl } from "@/lib/api"
import {
  HTML_RESIZE_MESSAGE_TYPE,
  MAX_HTML_PREVIEW_BYTES,
  buildSandboxedHtmlDocument,
} from "@/lib/html-preview"

type HtmlAttachmentPart = Extract<ContentPart, { type: "attachment" }>

const DEFAULT_INLINE_HEIGHT = 240
const MIN_INLINE_HEIGHT = 96
const MAX_INLINE_HEIGHT = 560

function HtmlSourceCode({ html }: { html: string }) {
  const lines = useHighlightedCode(html, "html")
  return (
    <CodeBlockContent>
      {lines.map((line, index) => (
        <CodeBlockLine key={index}>{line}</CodeBlockLine>
      ))}
    </CodeBlockContent>
  )
}

export function HtmlAttachmentBlock({
  attachment,
  className,
}: {
  attachment: HtmlAttachmentPart
  className?: string
}) {
  const url = getAttachmentUrl(attachment.id)
  const resizeToken = useId()
  const iframeRef = useRef<HTMLIFrameElement | null>(null)

  const [view, setView] = useState<"preview" | "code">("preview")
  const [fullscreen, setFullscreen] = useState(false)
  const [html, setHtml] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [inlineHeight, setInlineHeight] = useState(DEFAULT_INLINE_HEIGHT)

  useEffect(() => {
    if (attachment.size_bytes > MAX_HTML_PREVIEW_BYTES) {
      setHtml(null)
      setError(`HTML file is too large to preview (${formatBytes(attachment.size_bytes)}).`)
      return
    }

    const controller = new AbortController()
    setHtml(null)
    setError(null)
    setInlineHeight(DEFAULT_INLINE_HEIGHT)

    void (async () => {
      try {
        const res = await fetch(url, {
          credentials: "same-origin",
          signal: controller.signal,
        })
        if (!res.ok) {
          throw new Error(`HTTP ${res.status}`)
        }
        const text = await res.text()
        if (text.length > MAX_HTML_PREVIEW_BYTES) {
          throw new Error("HTML file exceeds 2 MB preview limit.")
        }
        if (!controller.signal.aborted) {
          setHtml(text)
        }
      } catch (err) {
        if (!controller.signal.aborted) {
          setError(err instanceof Error ? err.message : "Failed to load HTML preview.")
        }
      }
    })()

    return () => {
      controller.abort()
    }
  }, [attachment.size_bytes, url])

  useEffect(() => {
    function handleMessage(event: MessageEvent<unknown>) {
      if (event.source !== iframeRef.current?.contentWindow) return
      if (!event.data || typeof event.data !== "object") return
      const payload = event.data as { type?: unknown; token?: unknown; height?: unknown }
      if (payload.type !== HTML_RESIZE_MESSAGE_TYPE || payload.token !== resizeToken) return
      if (typeof payload.height !== "number" || !Number.isFinite(payload.height)) return
      const clamped = Math.min(
        Math.max(Math.ceil(payload.height), MIN_INLINE_HEIGHT),
        MAX_INLINE_HEIGHT,
      )
      setInlineHeight(clamped)
    }

    window.addEventListener("message", handleMessage)
    return () => {
      window.removeEventListener("message", handleMessage)
    }
  }, [resizeToken])

  const inlineSrcDoc = useMemo(
    () => (html !== null ? buildSandboxedHtmlDocument(html, { resizeToken }) : null),
    [html, resizeToken],
  )

  const fullscreenSrcDoc = useMemo(
    () => (html !== null ? buildSandboxedHtmlDocument(html) : null),
    [html],
  )

  const hasPreview = inlineSrcDoc !== null && error === null

  return (
    <>
      <CodeBlock size="sm" className={cn("w-full", className)}>
        <CodeBlockHeader className="border-b border-border/60 bg-muted/30 pb-2">
          <CodeBlockTitle className="flex min-w-0 items-center gap-1.5">
            <FileHtmlIcon className="size-3.5 shrink-0 text-muted-foreground" />
            <span className="truncate">{attachment.filename}</span>
            {attachment.size_bytes > 0 && (
              <span className="shrink-0 font-normal text-muted-foreground">
                · {formatBytes(attachment.size_bytes)}
              </span>
            )}
          </CodeBlockTitle>
          <CodeBlockActions>
            {hasPreview && (
              <>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-xs"
                  aria-label={view === "preview" ? "Show HTML source" : "Show rendered preview"}
                  title={view === "preview" ? "Show source" : "Show preview"}
                  onClick={() => setView((prev) => (prev === "preview" ? "code" : "preview"))}
                >
                  {view === "preview" ? <CodeIcon /> : <EyeIcon />}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-xs"
                  aria-label="Expand HTML preview"
                  title="Expand preview"
                  onClick={() => setFullscreen(true)}
                >
                  <ArrowsOutSimpleIcon />
                </Button>
              </>
            )}
            <Button
              variant="ghost"
              size="icon-xs"
              render={<a href={url} download={attachment.filename} />}
              aria-label={`Download ${attachment.filename}`}
              title={`Download ${attachment.filename}`}
            >
              <DownloadSimpleIcon />
            </Button>
            {html !== null && <CodeBlockCopyButton value={html} />}
          </CodeBlockActions>
        </CodeBlockHeader>

        {error !== null && (
          <div className="flex items-start gap-2 bg-destructive/5 px-3 py-2.5 text-xs text-destructive">
            <WarningCircleIcon className="mt-0.5 size-3.5 shrink-0" />
            <span className="min-w-0 break-words">{error}</span>
          </div>
        )}

        {error === null && html === null && (
          <div className="flex min-h-24 items-center justify-center gap-2 bg-card px-4 py-6 text-xs text-muted-foreground">
            <SpinnerGapIcon className="size-3.5 animate-spin" />
            <span>Loading HTML preview…</span>
          </div>
        )}

        {hasPreview && view === "preview" && (
          <iframe
            ref={iframeRef}
            title={attachment.filename}
            sandbox="allow-scripts"
            referrerPolicy="no-referrer"
            srcDoc={inlineSrcDoc}
            style={{ height: `${inlineHeight}px` }}
            className="block w-full border-0 bg-white"
          />
        )}

        {hasPreview && view === "code" && html !== null && <HtmlSourceCode html={html} />}
      </CodeBlock>

      <ResponsiveDialog open={fullscreen} onOpenChange={setFullscreen}>
        <ResponsiveDialogContent className="sm:max-w-5xl">
          <ResponsiveDialogHeader className="flex-row items-center justify-between gap-2 pe-8">
            <ResponsiveDialogTitle className="flex min-w-0 items-center gap-2 text-sm">
              <FileHtmlIcon className="size-4 shrink-0 text-muted-foreground" />
              <span className="truncate">{attachment.filename}</span>
            </ResponsiveDialogTitle>
            <div className="flex items-center gap-1">
              <Button
                variant="outline"
                size="xs"
                render={<a href={url} download={attachment.filename} />}
              >
                <DownloadSimpleIcon className="size-3.5" />
                HTML
              </Button>
              {html !== null && (
                <CodeBlockCopyButton value={html} variant="outline" size="icon-xs" />
              )}
            </div>
          </ResponsiveDialogHeader>
          <div className="min-h-0 flex-1 overflow-hidden rounded-md border border-border bg-white">
            {fullscreen && fullscreenSrcDoc !== null && (
              <iframe
                title={`${attachment.filename} (fullscreen)`}
                sandbox="allow-scripts"
                referrerPolicy="no-referrer"
                srcDoc={fullscreenSrcDoc}
                className="block h-[min(75dvh,46rem)] w-full border-0 bg-white"
              />
            )}
          </div>
        </ResponsiveDialogContent>
      </ResponsiveDialog>
    </>
  )
}
