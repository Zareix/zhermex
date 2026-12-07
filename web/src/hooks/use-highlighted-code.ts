import * as React from "react"

import { loadHighlighter } from "@/lib/highlighter"

type LoadedHighlighter = Awaited<ReturnType<typeof loadHighlighter>>
type Highlighter = NonNullable<LoadedHighlighter>
type HighlightState = Parameters<Highlighter["highlight"]>[1]

interface HighlightCache {
  highlighter: LoadedHighlighter | null
  text: string
  lines: React.ReactNode[]
  state?: HighlightState
}

const EMPTY_CACHE: HighlightCache = { highlighter: null, text: "", lines: [] }

export function useHighlightedCode(value: string, language: string) {
  // A trailing newline would render as an extra empty line.
  const code = value.endsWith("\n") ? value.slice(0, -1) : value
  const [loaded, setLoaded] = React.useState<{
    language: string
    highlighter: LoadedHighlighter
  } | null>(null)
  const highlighter: LoadedHighlighter | null =
    loaded && loaded.language === language ? loaded.highlighter : null

  React.useEffect(() => {
    let cancelled = false

    loadHighlighter(language)
      .then((next) => {
        if (!cancelled) {
          setLoaded({ language, highlighter: next })
        }
      })
      .catch(() => {})

    return () => {
      cancelled = true
    }
  }, [language])

  // Incremental tokenization cache kept in a ref: the complete lines are only
  // appended to (never derived during render through setState).
  const cacheRef = React.useRef<HighlightCache>(EMPTY_CACHE)

  const done = React.useMemo(() => {
    const cache = cacheRef.current
    let next: HighlightCache =
      cache.highlighter === highlighter && code.startsWith(cache.text)
        ? cache
        : { highlighter, text: "", lines: [] }

    const end = code.lastIndexOf("\n") + 1
    if (highlighter && end > next.text.length) {
      const result = highlighter.highlight(code.slice(next.text.length, end - 1), next.state)

      next = {
        highlighter,
        text: code.slice(0, end),
        lines: [...next.lines, ...result.lines],
        state: result.state,
      }
    }

    cacheRef.current = next
    return next
  }, [code, highlighter])

  // The last line is still being written, so it is tokenized on every render.
  const tail = code.slice(code.lastIndexOf("\n") + 1)

  return React.useMemo(() => {
    if (!highlighter) {
      return code.split("\n")
    }

    return [...done.lines, highlighter.highlight(tail, done.state).lines[0]]
  }, [code, highlighter, done, tail])
}
