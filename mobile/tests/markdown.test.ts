import { describe, expect, it } from 'bun:test'
import {
  decodeHtmlEntities,
  parseMarkdownBlocks,
  resolveInlineRuns,
} from '../src/lib/markdownAst'
import { highlightCodeToRuns, normalizeLanguage } from '../src/lib/syntaxHighlight'
import { DARK_THEME, LIGHT_THEME } from '../src/themePalette'

describe('markdownAst', () => {
  it('parses rich inline formatting (bold, italic, bold-italic, strikethrough, code, links)', () => {
    const md =
      'Hello **bold**, *italic*, ***both***, ~~strike~~, `a < b && c > d`, and [Zhermex](https://example.com).'
    const blocks = parseMarkdownBlocks(md)
    expect(blocks).toHaveLength(1)
    const para = blocks[0]
    expect(para?.kind).toBe('paragraph')
    if (para?.kind !== 'paragraph') return

    expect(para.runs.find((r) => r.text === 'bold')?.bold).toBe(true)
    expect(para.runs.find((r) => r.text === 'italic')?.italic).toBe(true)

    const both = para.runs.find((r) => r.text === 'both')
    expect(both?.bold).toBe(true)
    expect(both?.italic).toBe(true)

    expect(para.runs.find((r) => r.text === 'strike')?.strikethrough).toBe(true)

    const codeRun = para.runs.find((r) => r.code)
    expect(codeRun?.text.trim()).toBe('a < b && c > d')

    const linkRun = para.runs.find((r) => r.href === 'https://example.com')
    expect(linkRun?.text).toBe('Zhermex')

    const lightRuns = resolveInlineRuns(para.runs, LIGHT_THEME)
    const darkRuns = resolveInlineRuns(para.runs, DARK_THEME)
    expect(lightRuns.find((r) => r.code)?.backgroundColor).toBe(LIGHT_THEME.inlineCodeBg)
    expect(darkRuns.find((r) => r.code)?.backgroundColor).toBe(DARK_THEME.inlineCodeBg)
    expect(lightRuns.find((r) => r.href)?.color).toBe(LIGHT_THEME.link)
    expect(darkRuns.find((r) => r.href)?.color).toBe(DARK_THEME.link)
  })

  it('self-heals incomplete streaming markdown via remend', () => {
    const partial = 'Intro paragraph.\n\nStreaming **bold and `inline'
    const blocks = parseMarkdownBlocks(partial, true)
    expect(blocks).toHaveLength(2)
    expect(blocks[0]?.kind).toBe('paragraph')
    expect(blocks[1]?.kind).toBe('paragraph')
    if (blocks[1]?.kind === 'paragraph') {
      const hasBold = blocks[1].runs.some((r) => r.bold)
      const hasCode = blocks[1].runs.some((r) => r.code)
      expect(hasBold).toBe(true)
      expect(hasCode).toBe(true)
    }
  })

  it('marks unclosed fenced code blocks as incomplete while streaming', () => {
    const streamingCode = 'Before\n\n```rust\nfn main() {\n  println!("hi");'
    const blocks = parseMarkdownBlocks(streamingCode, true)
    expect(blocks).toHaveLength(2)
    const code = blocks[1]
    expect(code?.kind).toBe('code')
    if (code?.kind === 'code') {
      expect(code.language).toBe('rust')
      expect(code.incomplete).toBe(true)
      expect(code.code).toContain('fn main()')
    }
  })

  it('parses GFM tables with alignments and inline formatting', () => {
    const md = [
      '| Name | Role | Score |',
      '|:-----|:----:|------:|',
      '| Alice | **Admin** | `99` |',
      '| Bob | *User* | [profile](https://example.com/bob) |',
    ].join('\n')

    const blocks = parseMarkdownBlocks(md)
    expect(blocks).toHaveLength(1)
    const table = blocks[0]
    expect(table?.kind).toBe('table')
    if (table?.kind !== 'table') return

    expect(table.align).toEqual(['left', 'center', 'right'])
    expect(table.header).toHaveLength(3)
    expect(table.rows).toHaveLength(2)
    expect(table.rows[0]?.[1]?.[0]?.bold).toBe(true)
    expect(table.rows[0]?.[2]?.[0]?.code).toBe(true)
    expect(table.rows[1]?.[2]?.[0]?.href).toBe('https://example.com/bob')
  })

  it('parses nested lists, task lists, and nested blockquotes', () => {
    const md = [
      '- [x] Completed task',
      '- [ ] Pending task',
      '  - Nested bullet',
      '    1. Deep ordered',
      '',
      '> Level 1 quote',
      '> > Level 2 **nested** quote',
    ].join('\n')

    const blocks = parseMarkdownBlocks(md)
    expect(blocks).toHaveLength(2)

    const list = blocks[0]
    expect(list?.kind).toBe('list')
    if (list?.kind === 'list') {
      expect(list.items).toHaveLength(2)
      expect(list.items[0]?.task).toBe(true)
      expect(list.items[0]?.checked).toBe(true)
      expect(list.items[1]?.task).toBe(true)
      expect(list.items[1]?.checked).toBe(false)
      const nestedList = list.items[1]?.blocks.find((b) => b.kind === 'list')
      expect(nestedList?.kind).toBe('list')
      if (nestedList?.kind === 'list') {
        const deepOrdered = nestedList.items[0]?.blocks.find((b) => b.kind === 'list')
        expect(deepOrdered?.kind).toBe('list')
        if (deepOrdered?.kind === 'list') {
          expect(deepOrdered.ordered).toBe(true)
        }
      }
    }

    const quote = blocks[1]
    expect(quote?.kind).toBe('blockquote')
    if (quote?.kind === 'blockquote') {
      const innerQuote = quote.blocks.find((b) => b.kind === 'blockquote')
      expect(innerQuote?.kind).toBe('blockquote')
    }
  })

  it('parses standalone markdown images as image blocks', () => {
    const blocks = parseMarkdownBlocks('![Architecture](https://example.com/arch.png)')
    expect(blocks).toHaveLength(1)
    expect(blocks[0]).toMatchObject({
      kind: 'image',
      url: 'https://example.com/arch.png',
      alt: 'Architecture',
    })
  })

  it('decodes HTML entities cleanly', () => {
    expect(decodeHtmlEntities('a &lt; b &amp;&amp; c &gt; d &quot;ok&quot; &#39;x&#39;')).toBe(
      `a < b && c > d "ok" 'x'`,
    )
  })
})

describe('syntaxHighlight', () => {
  it('normalizes common language aliases', () => {
    expect(normalizeLanguage('ts')).toBe('typescript')
    expect(normalizeLanguage('RS')).toBe('rust')
    expect(normalizeLanguage('sh')).toBe('bash')
    expect(normalizeLanguage('yml')).toBe('yaml')
  })

  it('tokenizes TypeScript and Rust code into themed runs preserving exact source text', () => {
    const rustCode = '// greeting\nfn main() {\n  let n = 42;\n  println!("hi");\n}'
    const runs = highlightCodeToRuns(rustCode, 'rust', DARK_THEME.syntax)
    expect(runs.map((r) => r.text).join('')).toBe(rustCode)
    expect(runs.some((r) => r.color === DARK_THEME.syntax.keyword && r.bold)).toBe(true)
    expect(runs.some((r) => r.color === DARK_THEME.syntax.comment && r.italic)).toBe(true)
    expect(runs.some((r) => r.color === DARK_THEME.syntax.string)).toBe(true)
    expect(runs.some((r) => r.color === DARK_THEME.syntax.number)).toBe(true)
  })

  it('falls back cleanly to plain run for unknown languages', () => {
    const code = 'hello world'
    const runs = highlightCodeToRuns(code, 'unknownlang', LIGHT_THEME.syntax)
    expect(runs).toEqual([{ text: code, color: LIGHT_THEME.syntax.plain }])
  })
})
