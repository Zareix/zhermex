// Normalizes common LLM LaTeX delimiters (`$...$`, `\( ... \)`, `\[ ... \]`, and
// single-line `$$...$$` display blocks) into the `$$` forms handled by `@streamdown/math`
// with `singleDollarTextMath: false`, while leaving code spans/fences and currency untouched.

function isWhitespace(ch: string): boolean {
  return ch === " " || ch === "\t" || ch === "\n" || ch === "\r"
}

function isDigit(ch: string): boolean {
  return ch >= "0" && ch <= "9"
}

function isEscaped(text: string, index: number): boolean {
  let backslashes = 0
  for (let i = index - 1; i >= 0 && text[i] === "\\"; i -= 1) {
    backslashes += 1
  }
  return backslashes % 2 === 1
}

function parseOpeningFence(line: string): { char: string; length: number } | null {
  const match = /^[ ]{0,3}(`{3,}|~{3,})(.*)$/.exec(line)
  if (!match) return null
  const fence = match[1]
  const info = match[2]
  if (fence[0] === "`" && info.includes("`")) return null
  return { char: fence[0], length: fence.length }
}

function isClosingFence(line: string, char: string, minLength: number): boolean {
  const trimmed = line.replace(/^[ ]{0,3}/, "")
  let count = 0
  while (count < trimmed.length && trimmed[count] === char) {
    count += 1
  }
  if (count < minLength) return false
  return /^[ \t]*$/.test(trimmed.slice(count))
}

function findClosingInlineCode(text: string, from: number, tickCount: number): number {
  let i = from
  while (i < text.length) {
    if (text[i] === "`") {
      let run = 0
      while (i + run < text.length && text[i + run] === "`") {
        run += 1
      }
      if (run === tickCount) return i
      i += run
    } else {
      i += 1
    }
  }
  return -1
}

function findMatchingSingleDollar(text: string, openIndex: number): number {
  if (openIndex + 1 >= text.length) return -1
  const afterOpen = text[openIndex + 1]
  if (afterOpen === "$" || isWhitespace(afterOpen)) {
    return -1
  }

  let i = openIndex + 1
  while (i < text.length) {
    const ch = text[i]
    if (ch === "\\" && i + 1 < text.length) {
      i += 2
      continue
    }
    if (ch === "\n") {
      return -1
    }
    if (ch === "`") {
      let run = 0
      while (i + run < text.length && text[i + run] === "`") {
        run += 1
      }
      const close = findClosingInlineCode(text, i + run, run)
      if (close === -1) return -1
      i = close + run
      continue
    }
    if (ch === "$") {
      if (i + 1 < text.length && text[i + 1] === "$") {
        return -1
      }
      const prev = text[i - 1]
      const nextIsDigit = i + 1 < text.length && isDigit(text[i + 1])
      if (!isWhitespace(prev) && !nextIsDigit && !isEscaped(text, i)) {
        return i
      }
    }
    i += 1
  }
  return -1
}

function findClosingEscapedDelimiter(text: string, from: number, closingChar: string): number {
  let i = from
  while (i < text.length - 1) {
    if (text[i] === "\\" && text[i + 1] === closingChar && !isEscaped(text, i)) {
      return i
    }
    if (text[i] === "`") {
      let run = 0
      while (i + run < text.length && text[i + run] === "`") {
        run += 1
      }
      const close = findClosingInlineCode(text, i + run, run)
      if (close !== -1) {
        i = close + run
        continue
      }
      i += run
      continue
    }
    i += 1
  }
  return -1
}

function normalizeInlineSegment(segment: string): string {
  let out = ""
  let i = 0

  while (i < segment.length) {
    const ch = segment[i]

    // Preserve inline code spans untouched.
    if (ch === "`") {
      let run = 0
      while (i + run < segment.length && segment[i + run] === "`") {
        run += 1
      }
      const close = findClosingInlineCode(segment, i + run, run)
      if (close !== -1) {
        out += segment.slice(i, close + run)
        i = close + run
        continue
      }
      out += segment.slice(i, i + run)
      i += run
      continue
    }

    // Handle `\[ ... \]` and `\( ... \)` delimiters.
    if (ch === "\\" && i + 1 < segment.length && !isEscaped(segment, i)) {
      const next = segment[i + 1]
      if (next === "[") {
        const close = findClosingEscapedDelimiter(segment, i + 2, "]")
        if (close !== -1) {
          const inner = segment.slice(i + 2, close).trim()
          if (inner.length > 0) {
            const prefix = out.length > 0 && !out.endsWith("\n") ? "\n" : ""
            out += `${prefix}$$\n${inner}\n$$\n`
            i = close + 2
            continue
          }
        }
      } else if (next === "(") {
        const close = findClosingEscapedDelimiter(segment, i + 2, ")")
        if (close !== -1) {
          const inner = segment.slice(i + 2, close).trim()
          if (inner.length > 0 && !inner.includes("\n\n")) {
            out += `$$${inner}$$`
            i = close + 2
            continue
          }
        }
      } else if (next === "$") {
        out += "\\$"
        i += 2
        continue
      }
    }

    // Preserve existing inline `$$...$$` spans untouched.
    if (ch === "$" && segment[i + 1] === "$" && !isEscaped(segment, i)) {
      let close = i + 2
      let found = -1
      while (close < segment.length - 1) {
        if (segment[close] === "$" && segment[close + 1] === "$" && !isEscaped(segment, close)) {
          found = close
          break
        }
        close += 1
      }
      if (found !== -1) {
        out += segment.slice(i, found + 2)
        i = found + 2
        continue
      }
    }

    // Convert Pandoc-valid single-dollar inline math `$...$` to `$$...$$`.
    if (ch === "$" && segment[i + 1] !== "$" && !isEscaped(segment, i)) {
      const close = findMatchingSingleDollar(segment, i)
      if (close !== -1) {
        const inner = segment.slice(i + 1, close)
        out += `$$${inner}$$`
        i = close + 1
        continue
      }
    }

    out += ch
    i += 1
  }

  return out
}

export function normalizeMathMarkdown(markdown: string): string {
  if (!markdown.includes("$") && !markdown.includes("\\[") && !markdown.includes("\\(")) {
    return markdown
  }

  const lines = markdown.replace(/\r\n?/g, "\n").split("\n")
  const out: string[] = []
  let proseBuffer: string[] = []
  let openFence: { char: string; length: number } | null = null
  let inDollarBlock = false

  function flushProse() {
    if (proseBuffer.length === 0) return
    out.push(normalizeInlineSegment(proseBuffer.join("\n")))
    proseBuffer = []
  }

  for (const line of lines) {
    if (openFence) {
      out.push(line)
      if (isClosingFence(line, openFence.char, openFence.length)) {
        openFence = null
      }
      continue
    }

    if (inDollarBlock) {
      out.push(line)
      if (/^[ ]{0,3}\$\$[ \t]*$/.test(line)) {
        inDollarBlock = false
      }
      continue
    }

    const fence = parseOpeningFence(line)
    if (fence) {
      flushProse()
      openFence = fence
      out.push(line)
      continue
    }

    // Multi-line `$$` block opener.
    if (/^[ ]{0,3}\$\$[ \t]*$/.test(line)) {
      flushProse()
      inDollarBlock = true
      out.push(line)
      continue
    }

    // Standalone single-line `$$expr$$` block -> expand to multi-line `$$\nexpr\n$$`
    // so Streamdown renders it in KaTeX display mode rather than inline mode.
    const singleLineDisplay = /^([ ]{0,3})\$\$(.+?)\$\$[ \t]*$/.exec(line)
    if (singleLineDisplay) {
      const inner = singleLineDisplay[2].trim()
      if (inner.length > 0 && !inner.includes("$$")) {
        flushProse()
        const indent = singleLineDisplay[1]
        out.push(`${indent}$$\n${indent}${inner}\n${indent}$$`)
        continue
      }
    }

    proseBuffer.push(line)
  }

  flushProse()
  return out.join("\n")
}
