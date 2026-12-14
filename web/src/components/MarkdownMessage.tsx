import { math } from "@streamdown/math"

import "katex/dist/katex.min.css"
import { type ComponentProps, type ReactNode, Suspense, lazy, useMemo } from "react"
import { type Components, Streamdown, useIsCodeFenceIncomplete } from "streamdown"

import {
  CodeBlock,
  CodeBlockActions,
  CodeBlockContent,
  CodeBlockCopyButton,
  CodeBlockHeader,
  CodeBlockLine,
  CodeBlockTitle,
} from "@/components/ui/code-block"
import { Skeleton } from "@/components/ui/skeleton"
import { useHighlightedCode } from "@/hooks/use-highlighted-code"
import { normalizeMathMarkdown } from "@/lib/math-markdown"

// Pele (and its parsers) only ship when a Mermaid fence actually renders.
const MermaidBlock = lazy(() =>
  import("@/components/MermaidBlock").then((mod) => ({ default: mod.MermaidBlock })),
)

function extractText(node: ReactNode): string {
  if (typeof node === "string") return node
  if (typeof node === "number") return String(node)
  if (Array.isArray(node)) return node.map(extractText).join("")
  return ""
}

export function HighlightedCodeBlock({
  code,
  language = "",
  title,
  size = "sm",
  variant = "default",
  lineNumbers = false,
  wrap = false,
  isIncomplete = false,
  className,
  contentClassName,
}: {
  code: string
  language?: string
  title?: string
  size?: "default" | "sm"
  variant?: "default" | "destructive"
  lineNumbers?: boolean
  wrap?: boolean
  isIncomplete?: boolean
  className?: string
  contentClassName?: string
}) {
  const normalized = code.endsWith("\n") ? code.slice(0, -1) : code
  const lines = useHighlightedCode(normalized, language)
  const headerTitle = title ?? (language || undefined)

  return (
    <CodeBlock size={size} variant={variant} className={className}>
      {headerTitle ? (
        <CodeBlockHeader>
          <CodeBlockTitle>{headerTitle}</CodeBlockTitle>
          <CodeBlockActions>
            <CodeBlockCopyButton value={normalized} disabled={isIncomplete} />
          </CodeBlockActions>
        </CodeBlockHeader>
      ) : (
        <CodeBlockActions>
          <CodeBlockCopyButton value={normalized} disabled={isIncomplete} />
        </CodeBlockActions>
      )}
      <CodeBlockContent lineNumbers={lineNumbers} wrap={wrap} className={contentClassName}>
        {lines.map((line, index) => (
          <CodeBlockLine key={index}>{line}</CodeBlockLine>
        ))}
      </CodeBlockContent>
    </CodeBlock>
  )
}

function MarkdownCode({
  className,
  children,
  node: _node,
  ...props
}: ComponentProps<"code"> & { node?: unknown; "data-block"?: string }) {
  const isIncomplete = useIsCodeFenceIncomplete()
  const isBlock = "data-block" in props

  if (!isBlock) {
    return (
      <code className="rounded bg-muted px-1.5 py-0.5 font-mono text-[0.85em]" {...props}>
        {children}
      </code>
    )
  }

  const match = /language-([\w+#.-]+)/.exec(className ?? "")
  const language = match?.[1] ?? ""
  const raw = extractText(children).replace(/\n$/, "")

  if (language.toLowerCase() === "mermaid") {
    return (
      <Suspense fallback={<Skeleton className="my-2 h-24 w-full rounded-xl" />}>
        <MermaidBlock code={raw} isIncomplete={isIncomplete} className="my-2" />
      </Suspense>
    )
  }

  return (
    <HighlightedCodeBlock
      code={raw}
      language={language}
      isIncomplete={isIncomplete}
      size="sm"
      className="my-2"
    />
  )
}

const markdownComponents: Components = {
  code: MarkdownCode,
}

const streamdownPlugins = { math }

export function MarkdownMessage({
  content,
  isStreaming = false,
}: {
  content: string
  isStreaming?: boolean
}) {
  const normalizedContent = useMemo(() => normalizeMathMarkdown(content), [content])

  return (
    <Streamdown
      mode={isStreaming ? "streaming" : "static"}
      isAnimating={isStreaming}
      plugins={streamdownPlugins}
      components={markdownComponents}
      linkSafety={{ enabled: false }}
      className="min-w-0 space-y-2.5 text-sm leading-relaxed break-words [&>*:first-child]:mt-0 [&>*:last-child]:mb-0"
    >
      {normalizedContent}
    </Streamdown>
  )
}
