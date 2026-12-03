import type { SelectableTextRun } from 'app-selectabletext'
import { marked, type Token, type Tokens } from 'marked'
import remend from 'remend'
import type { ThemeColors } from '../theme'

export interface InlineRunSpec {
  text: string
  bold?: boolean
  italic?: boolean
  strikethrough?: boolean
  code?: boolean
  href?: string
}

export interface MarkdownImageSpec {
  url: string
  alt: string
}

export interface MarkdownListItemNode {
  task: boolean
  checked: boolean
  blocks: MarkdownBlockNode[]
}

export type TableAlign = 'left' | 'center' | 'right' | null

export type MarkdownBlockNode =
  | {
      kind: 'heading'
      level: number
      runs: InlineRunSpec[]
      raw: string
    }
  | {
      kind: 'paragraph'
      runs: InlineRunSpec[]
      raw: string
    }
  | {
      kind: 'image'
      url: string
      alt: string
      raw: string
    }
  | {
      kind: 'code'
      language: string
      code: string
      incomplete: boolean
      raw: string
    }
  | {
      kind: 'blockquote'
      blocks: MarkdownBlockNode[]
      raw: string
    }
  | {
      kind: 'list'
      ordered: boolean
      start: number
      items: MarkdownListItemNode[]
      raw: string
    }
  | {
      kind: 'table'
      align: TableAlign[]
      header: InlineRunSpec[][]
      rows: InlineRunSpec[][][]
      raw: string
    }
  | {
      kind: 'hr'
      raw: string
    }

interface InlineContext {
  bold?: boolean
  italic?: boolean
  strikethrough?: boolean
  href?: string
}

const NAMED_ENTITIES: Record<string, string> = {
  amp: '&',
  lt: '<',
  gt: '>',
  quot: '"',
  apos: "'",
  nbsp: '\u00a0',
}

export function decodeHtmlEntities(input: string): string {
  if (!input.includes('&')) return input
  return input.replace(/&(#x[0-9a-fA-F]+|#[0-9]+|[a-zA-Z]+);/g, (match, entity: string) => {
    if (entity.startsWith('#x') || entity.startsWith('#X')) {
      const code = Number.parseInt(entity.slice(2), 16)
      return Number.isFinite(code) ? String.fromCodePoint(code) : match
    }
    if (entity.startsWith('#')) {
      const code = Number.parseInt(entity.slice(1), 10)
      return Number.isFinite(code) ? String.fromCodePoint(code) : match
    }
    return NAMED_ENTITIES[entity] ?? match
  })
}

function pushInlineRun(out: InlineRunSpec[], text: string, spec: Omit<InlineRunSpec, 'text'>) {
  if (text.length === 0) return
  const prev = out[out.length - 1]
  if (
    prev &&
    Boolean(prev.bold) === Boolean(spec.bold) &&
    Boolean(prev.italic) === Boolean(spec.italic) &&
    Boolean(prev.strikethrough) === Boolean(spec.strikethrough) &&
    Boolean(prev.code) === Boolean(spec.code) &&
    prev.href === spec.href
  ) {
    prev.text += text
    return
  }
  const run: InlineRunSpec = { text }
  if (spec.bold) run.bold = true
  if (spec.italic) run.italic = true
  if (spec.strikethrough) run.strikethrough = true
  if (spec.code) run.code = true
  if (spec.href) run.href = spec.href
  out.push(run)
}

function collectInlineRuns(tokens: Token[] | undefined, ctx: InlineContext, out: InlineRunSpec[]) {
  if (!tokens || tokens.length === 0) return

  for (const token of tokens) {
    switch (token.type) {
      case 'text': {
        const textToken = token as Tokens.Text
        if (textToken.tokens && textToken.tokens.length > 0) {
          collectInlineRuns(textToken.tokens, ctx, out)
        } else {
          pushInlineRun(out, decodeHtmlEntities(textToken.text), ctx)
        }
        break
      }

      case 'escape': {
        const esc = token as Tokens.Escape
        pushInlineRun(out, decodeHtmlEntities(esc.text), ctx)
        break
      }

      case 'strong': {
        const strong = token as Tokens.Strong
        collectInlineRuns(strong.tokens, { ...ctx, bold: true }, out)
        break
      }

      case 'em': {
        const em = token as Tokens.Em
        collectInlineRuns(em.tokens, { ...ctx, italic: true }, out)
        break
      }

      case 'del': {
        const del = token as Tokens.Del
        collectInlineRuns(del.tokens, { ...ctx, strikethrough: true }, out)
        break
      }

      case 'codespan': {
        const code = token as Tokens.Codespan
        // Pad inline code with narrow no-break spaces so background highlights breathe without wrapping a stray edge space.
        pushInlineRun(out, `\u202f${decodeHtmlEntities(code.text)}\u202f`, {
          ...ctx,
          code: true,
        })
        break
      }

      case 'link': {
        const link = token as Tokens.Link
        const href = link.href?.trim() || undefined
        if (link.tokens && link.tokens.length > 0) {
          collectInlineRuns(link.tokens, { ...ctx, href }, out)
        } else {
          pushInlineRun(out, decodeHtmlEntities(link.text || link.href), { ...ctx, href })
        }
        break
      }

      case 'image': {
        const image = token as Tokens.Image
        const label = decodeHtmlEntities(image.text || 'image')
        const href = image.href?.trim() || undefined
        pushInlineRun(out, label, { ...ctx, href })
        break
      }

      case 'br': {
        pushInlineRun(out, '\n', ctx)
        break
      }

      case 'html': {
        const html = token as Tokens.HTML
        const stripped = html.text.replace(/<br\s*\/?>/gi, '\n').replace(/<[^>]+>/g, '')
        if (stripped.length > 0) {
          pushInlineRun(out, decodeHtmlEntities(stripped), ctx)
        }
        break
      }

      case 'checkbox': {
        // Rendered natively as a task checkbox in ListBlockView.
        break
      }

      default: {
        const fallback = (token as { text?: string; raw?: string }).text ?? token.raw
        if (typeof fallback === 'string' && fallback.length > 0) {
          pushInlineRun(out, decodeHtmlEntities(fallback), ctx)
        }
        break
      }
    }
  }
}

function isStandaloneImageParagraph(token: Tokens.Paragraph): Tokens.Image | null {
  if (!token.tokens || token.tokens.length === 0) return null
  const nonEmpty = token.tokens.filter((child) => {
    if (child.type === 'text') {
      return (child as Tokens.Text).text.trim().length > 0
    }
    return true
  })
  if (nonEmpty.length === 1 && nonEmpty[0]?.type === 'image') {
    return nonEmpty[0] as Tokens.Image
  }
  return null
}

function hasUnclosedCodeFence(source: string): boolean {
  const lines = source.replace(/\r\n/g, '\n').split('\n')
  let openFenceChar: '`' | '~' | null = null
  let openFenceLen = 0

  for (const line of lines) {
    const trimmed = line.trimStart()
    if (openFenceChar === null) {
      const openMatch = /^(`{3,}|~{3,})/.exec(trimmed)
      if (openMatch && openMatch[1]) {
        openFenceChar = openMatch[1][0] as '`' | '~'
        openFenceLen = openMatch[1].length
      }
    } else {
      const closePattern = openFenceChar === '`' ? /^(`{3,})\s*$/ : /^(~{3,})\s*$/
      const closeMatch = closePattern.exec(trimmed)
      if (closeMatch && closeMatch[1] && closeMatch[1].length >= openFenceLen) {
        openFenceChar = null
        openFenceLen = 0
      }
    }
  }

  return openFenceChar !== null
}

function convertTokensToBlocks(tokens: Token[]): MarkdownBlockNode[] {
  const blocks: MarkdownBlockNode[] = []

  for (const token of tokens) {
    switch (token.type) {
      case 'space':
      case 'def':
      case 'checkbox':
        break

      case 'heading': {
        const heading = token as Tokens.Heading
        const runs: InlineRunSpec[] = []
        collectInlineRuns(heading.tokens, {}, runs)
        if (runs.length === 0 && heading.text) {
          runs.push({ text: decodeHtmlEntities(heading.text) })
        }
        blocks.push({
          kind: 'heading',
          level: heading.depth,
          runs,
          raw: heading.raw,
        })
        break
      }

      case 'paragraph': {
        const para = token as Tokens.Paragraph
        const standaloneImg = isStandaloneImageParagraph(para)
        if (standaloneImg && standaloneImg.href?.trim()) {
          blocks.push({
            kind: 'image',
            url: standaloneImg.href.trim(),
            alt: decodeHtmlEntities(standaloneImg.text || ''),
            raw: para.raw,
          })
          break
        }
        const runs: InlineRunSpec[] = []
        collectInlineRuns(para.tokens, {}, runs)
        if (runs.length === 0 && para.text) {
          runs.push({ text: decodeHtmlEntities(para.text) })
        }
        if (runs.length > 0) {
          blocks.push({
            kind: 'paragraph',
            runs,
            raw: para.raw,
          })
        }
        break
      }

      case 'text': {
        // Tight list items often emit a top-level `text` token with inline `tokens`.
        const textToken = token as Tokens.Text
        const runs: InlineRunSpec[] = []
        if (textToken.tokens && textToken.tokens.length > 0) {
          collectInlineRuns(textToken.tokens, {}, runs)
        } else if (textToken.text) {
          runs.push({ text: decodeHtmlEntities(textToken.text) })
        }
        if (runs.length > 0) {
          blocks.push({
            kind: 'paragraph',
            runs,
            raw: textToken.raw,
          })
        }
        break
      }

      case 'code': {
        const code = token as Tokens.Code
        blocks.push({
          kind: 'code',
          language: (code.lang ?? '').trim(),
          code: code.text,
          incomplete: false,
          raw: code.raw,
        })
        break
      }

      case 'blockquote': {
        const quote = token as Tokens.Blockquote
        const nestedBlocks = convertTokensToBlocks(quote.tokens ?? [])
        if (nestedBlocks.length > 0) {
          blocks.push({
            kind: 'blockquote',
            blocks: nestedBlocks,
            raw: quote.raw,
          })
        }
        break
      }

      case 'list': {
        const list = token as Tokens.List
        const startNumber = typeof list.start === 'number' && Number.isFinite(list.start) ? list.start : 1
        const items: MarkdownListItemNode[] = list.items.map((item) => {
          const itemTokens = (item.tokens ?? []).filter((t) => t.type !== 'checkbox')
          const itemBlocks = convertTokensToBlocks(itemTokens)
          return {
            task: Boolean(item.task),
            checked: Boolean(item.checked),
            blocks:
              itemBlocks.length > 0
                ? itemBlocks
                : [{ kind: 'paragraph', runs: [{ text: decodeHtmlEntities(item.text) }], raw: item.raw }],
          }
        })
        blocks.push({
          kind: 'list',
          ordered: Boolean(list.ordered),
          start: startNumber,
          items,
          raw: list.raw,
        })
        break
      }

      case 'table': {
        const table = token as Tokens.Table
        const header = table.header.map((cell) => {
          const runs: InlineRunSpec[] = []
          collectInlineRuns(cell.tokens, {}, runs)
          return runs.length > 0 ? runs : [{ text: decodeHtmlEntities(cell.text) }]
        })
        const rows = table.rows.map((row) =>
          row.map((cell) => {
            const runs: InlineRunSpec[] = []
            collectInlineRuns(cell.tokens, {}, runs)
            return runs.length > 0 ? runs : [{ text: decodeHtmlEntities(cell.text) }]
          }),
        )
        blocks.push({
          kind: 'table',
          align: table.align,
          header,
          rows,
          raw: table.raw,
        })
        break
      }

      case 'hr': {
        blocks.push({
          kind: 'hr',
          raw: token.raw,
        })
        break
      }

      case 'html': {
        const html = token as Tokens.HTML
        const cleaned = html.text
          .replace(/<!--[\s\S]*?-->/g, '')
          .replace(/<br\s*\/?>/gi, '\n')
          .replace(/<[^>]+>/g, '')
          .trim()
        if (cleaned.length > 0) {
          blocks.push({
            kind: 'paragraph',
            runs: [{ text: decodeHtmlEntities(cleaned) }],
            raw: html.raw,
          })
        }
        break
      }

      default:
        break
    }
  }

  return blocks
}

/**
 * Parses GFM Markdown into typed native-friendly AST blocks.
 * Pre-processes content with `remend` so incomplete streaming delimiters
 * (`**`, `*`, `` ` ``, `~~`, links, fences) render gracefully without flicker.
 */
export function parseMarkdownBlocks(source: string, isStreaming = false): MarkdownBlockNode[] {
  const normalized = source.replace(/\r\n/g, '\n')
  if (normalized.trim().length === 0) {
    return []
  }

  const unclosedFence = hasUnclosedCodeFence(normalized)
  const healed = remend(normalized)
  const tokens = marked.lexer(healed, { gfm: true, breaks: false })
  const blocks = convertTokensToBlocks(tokens)

  if ((unclosedFence || isStreaming) && unclosedFence && blocks.length > 0) {
    const last = blocks[blocks.length - 1]
    if (last && last.kind === 'code') {
      blocks[blocks.length - 1] = {
        ...last,
        incomplete: true,
        raw: `${last.raw}::streaming`,
      }
    }
  }

  return blocks
}

/**
 * Resolves theme-agnostic `InlineRunSpec[]` into native `SelectableTextRun[]`
 * using the active light/dark `ThemeColors`.
 */
export function resolveInlineRuns(
  specs: InlineRunSpec[],
  colors: ThemeColors,
  options?: { baseColor?: number; strikeAll?: boolean },
): SelectableTextRun[] {
  const result: SelectableTextRun[] = []
  for (const spec of specs) {
    if (spec.text.length === 0) continue
    const run: SelectableTextRun = {
      text: spec.text,
    }
    if (spec.bold) run.bold = true
    if (spec.italic) run.italic = true
    if (spec.strikethrough || options?.strikeAll) run.strikethrough = true
    if (spec.code) {
      run.code = true
      run.backgroundColor = colors.inlineCodeBg
      run.color = spec.href ? colors.link : colors.inlineCodeText
    } else if (spec.href) {
      run.color = colors.link
    } else if (options?.baseColor !== undefined) {
      run.color = options.baseColor
    }
    if (spec.href) {
      run.href = spec.href
    }
    result.push(run)
  }
  return result
}

/** Plain text length of inline runs, used to estimate clean GFM table column widths. */
export function inlineRunsPlainLength(specs: InlineRunSpec[]): number {
  let len = 0
  for (const spec of specs) {
    len += spec.text.length
  }
  return len
}
