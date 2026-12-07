import {
  ArrowsOutSimpleIcon,
  CodeIcon,
  DownloadSimpleIcon,
  EyeIcon,
  GraphIcon,
  SpinnerGapIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react"
import { cn } from "cn"
import {
  detectType,
  load,
  mountAsync,
  PeleError,
  type MountOptions,
  type Mounted,
  type RenderResult,
} from "pele/lazy"
import { useEffect, useRef, useState } from "react"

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

function formatPeleError(error: unknown): string {
  if (error instanceof PeleError) {
    const firstLine = error.message.split("\n")[0]?.trim() || error.message
    if (error.line > 0 && !new RegExp(`\\bline\\s+${error.line}\\b`, "i").test(firstLine)) {
      return `Line ${error.line}: ${firstLine}`
    }
    return firstLine
  }
  if (error instanceof Error) {
    return error.message
  }
  return String(error)
}

function downloadSvg(svg: string, diagramType?: string) {
  const blob = new Blob([svg], { type: "image/svg+xml;charset=utf-8" })
  const url = URL.createObjectURL(blob)
  const a = document.createElement("a")
  a.href = url
  a.download = `diagram${diagramType ? `-${diagramType}` : ""}.svg`
  document.body.appendChild(a)
  a.click()
  a.remove()
  URL.revokeObjectURL(url)
}

interface PeleCanvasProps {
  code: string
  zoom: MountOptions["zoom"]
  visible?: boolean
  className?: string
  onResult?: (result: RenderResult) => void
  onError?: (error: unknown) => void
}

function PeleCanvas({ code, zoom, visible = true, className, onResult, onError }: PeleCanvasProps) {
  const containerRef = useRef<HTMLDivElement | null>(null)
  const mountedRef = useRef<Mounted | null>(null)
  const onResultRef = useRef(onResult)
  const onErrorRef = useRef(onError)
  onResultRef.current = onResult
  onErrorRef.current = onError

  const zoomRef = useRef(zoom)
  zoomRef.current = zoom

  useEffect(() => {
    const el = containerRef.current
    if (!el) return

    let cancelled = false
    const options: MountOptions = {
      zoom: zoomRef.current,
      linkRel: "noopener noreferrer nofollow",
      onRender(result) {
        if (!cancelled) {
          onResultRef.current?.(result)
        }
      },
      onError(err) {
        if (!cancelled) {
          onErrorRef.current?.(err)
        }
      },
    }

    const existing = mountedRef.current
    if (existing) {
      void (async () => {
        try {
          const detected = detectType(code)
          await load(detected)
        } catch {
          // Let pele report parse/detection errors via onError below.
        }
        // oxlint-disable-next-line typescript/no-unnecessary-condition -- set by the cleanup closure
        if (cancelled) return
        existing.update(code, options)
      })()
    } else {
      void mountAsync(el, code, options)
        .then((instance) => {
          if (cancelled) {
            instance.destroy()
            return
          }
          mountedRef.current = instance
        })
        .catch((err) => {
          if (!cancelled) {
            onErrorRef.current?.(err)
          }
        })
    }

    return () => {
      cancelled = true
    }
  }, [code])

  useEffect(() => {
    return () => {
      mountedRef.current?.destroy()
      mountedRef.current = null
    }
  }, [])

  useEffect(() => {
    if (visible) {
      mountedRef.current?.refresh()
    }
  }, [visible])

  return (
    <div
      ref={containerRef}
      className={cn(
        "pele pele-managed relative w-full overflow-hidden bg-card px-4 py-4 [&>svg]:mx-auto [&>svg]:block",
        className,
      )}
    />
  )
}

function MermaidSourceCode({ code }: { code: string }) {
  const lines = useHighlightedCode(code, "mermaid")
  return (
    <CodeBlockContent>
      {lines.map((line, index) => (
        <CodeBlockLine key={index}>{line}</CodeBlockLine>
      ))}
    </CodeBlockContent>
  )
}

export function MermaidBlock({
  code,
  isIncomplete = false,
  className,
}: {
  code: string
  isIncomplete?: boolean
  className?: string
}) {
  const normalized = code.endsWith("\n") ? code.slice(0, -1) : code
  const [view, setView] = useState<"diagram" | "code">("diagram")
  const [fullscreen, setFullscreen] = useState(false)
  const [result, setResult] = useState<RenderResult | null>(null)
  const [error, setError] = useState<unknown>(null)

  const hasDiagram = result !== null
  const showError = !isIncomplete && error !== null
  const showDiagramCanvas = view === "diagram" && !showError

  const titleLabel = result?.type ? `mermaid · ${result.type}` : "mermaid"

  return (
    <>
      <CodeBlock size="sm" className={className}>
        <CodeBlockHeader className="border-b border-border/60 bg-muted/30 pb-2">
          <CodeBlockTitle className="flex items-center gap-1.5">
            <GraphIcon className="size-3.5 text-muted-foreground" />
            <span>{titleLabel}</span>
          </CodeBlockTitle>
          <CodeBlockActions>
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              aria-label={view === "diagram" ? "Show Mermaid source" : "Show rendered diagram"}
              title={view === "diagram" ? "Show source" : "Show diagram"}
              onClick={() => setView((prev) => (prev === "diagram" ? "code" : "diagram"))}
            >
              {view === "diagram" ? <CodeIcon /> : <EyeIcon />}
            </Button>
            {hasDiagram && (
              <>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-xs"
                  aria-label="Download SVG"
                  title="Download SVG"
                  disabled={isIncomplete}
                  onClick={() => downloadSvg(result.svg, result.type)}
                >
                  <DownloadSimpleIcon />
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-xs"
                  aria-label="Expand diagram"
                  title="Expand diagram"
                  disabled={isIncomplete}
                  onClick={() => setFullscreen(true)}
                >
                  <ArrowsOutSimpleIcon />
                </Button>
              </>
            )}
            <CodeBlockCopyButton value={normalized} disabled={isIncomplete} />
          </CodeBlockActions>
        </CodeBlockHeader>

        <div className={cn("relative", !showDiagramCanvas && "hidden")}>
          {isIncomplete ? (
            // Streaming fence: never mount Pele on partial source (it would
            // re-parse on every token); the diagram mounts once it is complete.
            <div className="flex min-h-20 items-center justify-center gap-2 bg-card px-4 py-6 text-xs text-muted-foreground">
              <SpinnerGapIcon className="size-3.5 animate-spin" />
              <span>Rendering diagram…</span>
            </div>
          ) : (
            <PeleCanvas
              code={normalized}
              zoom="auto"
              visible={showDiagramCanvas}
              className="max-h-[min(70dvh,36rem)] min-h-20"
              onResult={(next) => {
                setResult(next)
                setError(null)
              }}
              onError={(err) => {
                setError(err)
              }}
            />
          )}
        </div>

        {showError && (
          <div className="flex flex-col">
            <div className="flex items-start gap-2 border-b border-destructive/20 bg-destructive/5 px-3 py-2 text-xs text-destructive">
              <WarningCircleIcon className="mt-0.5 size-3.5 shrink-0" />
              <span className="min-w-0 break-words">{formatPeleError(error)}</span>
            </div>
            <MermaidSourceCode code={normalized} />
          </div>
        )}

        {view === "code" && !showError && <MermaidSourceCode code={normalized} />}
      </CodeBlock>

      <ResponsiveDialog open={fullscreen} onOpenChange={setFullscreen}>
        <ResponsiveDialogContent className="sm:max-w-5xl">
          <ResponsiveDialogHeader className="flex-row items-center justify-between gap-2 pe-8">
            <ResponsiveDialogTitle className="flex items-center gap-2 text-sm">
              <GraphIcon className="size-4 text-muted-foreground" />
              <span>{titleLabel}</span>
            </ResponsiveDialogTitle>
            <div className="flex items-center gap-1">
              {hasDiagram && (
                <Button
                  type="button"
                  variant="outline"
                  size="xs"
                  onClick={() => downloadSvg(result.svg, result.type)}
                >
                  <DownloadSimpleIcon className="size-3.5" />
                  SVG
                </Button>
              )}
              <CodeBlockCopyButton value={normalized} variant="outline" size="icon-xs" />
            </div>
          </ResponsiveDialogHeader>
          <div className="min-h-0 flex-1 overflow-auto rounded-md border border-border bg-card">
            {fullscreen && !isIncomplete && (
              <PeleCanvas
                code={normalized}
                zoom={{ always: true, maxScale: 6 }}
                className="min-h-[min(68dvh,38rem)] p-6"
              />
            )}
          </div>
        </ResponsiveDialogContent>
      </ResponsiveDialog>
    </>
  )
}
