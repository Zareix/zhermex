import type { SelectableTextRun } from 'app-selectabletext'
import type { Grammar, Token, TokenStream } from 'prismjs'
import { Prism } from './prismSetup'
import 'prismjs/components/prism-clike'
import 'prismjs/components/prism-c'
import 'prismjs/components/prism-cpp'
import 'prismjs/components/prism-javascript'
import 'prismjs/components/prism-typescript'
import 'prismjs/components/prism-jsx'
import 'prismjs/components/prism-tsx'
import 'prismjs/components/prism-rust'
import 'prismjs/components/prism-python'
import 'prismjs/components/prism-bash'
import 'prismjs/components/prism-json'
import 'prismjs/components/prism-yaml'
import 'prismjs/components/prism-toml'
import 'prismjs/components/prism-sql'
import 'prismjs/components/prism-swift'
import 'prismjs/components/prism-kotlin'
import 'prismjs/components/prism-go'
import 'prismjs/components/prism-css'
import 'prismjs/components/prism-markup'
import 'prismjs/components/prism-markdown'
import 'prismjs/components/prism-diff'
import 'prismjs/components/prism-docker'
import 'prismjs/components/prism-nix'
import type { SyntaxThemeColors } from '../theme'

const MAX_HIGHLIGHT_CHARS = 16_000

const LANGUAGE_ALIASES: Record<string, string> = {
  ts: 'typescript',
  mts: 'typescript',
  cts: 'typescript',
  js: 'javascript',
  mjs: 'javascript',
  cjs: 'javascript',
  jsx: 'jsx',
  tsx: 'tsx',
  rs: 'rust',
  py: 'python',
  python3: 'python',
  sh: 'bash',
  shell: 'bash',
  zsh: 'bash',
  fish: 'bash',
  console: 'bash',
  yml: 'yaml',
  kt: 'kotlin',
  kts: 'kotlin',
  md: 'markdown',
  mdx: 'markdown',
  html: 'markup',
  xml: 'markup',
  svg: 'markup',
  dockerfile: 'docker',
  'c++': 'cpp',
  cc: 'cpp',
  cxx: 'cpp',
  h: 'c',
  hpp: 'cpp',
  golang: 'go',
  jsonc: 'json',
  json5: 'json',
  patch: 'diff',
  postgres: 'sql',
  postgresql: 'sql',
  sqlite: 'sql',
  mysql: 'sql',
}

interface TokenStyle {
  color: number
  bold?: boolean
  italic?: boolean
}

export function normalizeLanguage(raw: string): string {
  const cleaned = raw.trim().toLowerCase().split(/\s+/)[0] ?? ''
  if (cleaned.length === 0) return ''
  return LANGUAGE_ALIASES[cleaned] ?? cleaned
}

function getPrismGrammar(language: string): Grammar | null {
  const normalized = normalizeLanguage(language)
  if (!normalized || normalized === 'text' || normalized === 'plain' || normalized === 'plaintext') {
    return null
  }
  const grammar = Prism.languages[normalized]
  return grammar && typeof grammar === 'object' ? grammar : null
}

function styleForTokenType(
  type: string,
  alias: string | string[] | undefined,
  palette: SyntaxThemeColors,
): TokenStyle {
  const names = [type]
  if (typeof alias === 'string') {
    names.push(alias)
  } else if (Array.isArray(alias)) {
    names.push(...alias)
  }

  for (const name of names) {
    switch (name) {
      case 'comment':
      case 'prolog':
      case 'doctype':
      case 'cdata':
        return { color: palette.comment, italic: true }

      case 'keyword':
      case 'atrule':
      case 'rule':
      case 'important':
      case 'directive':
      case 'directive-hash':
      case 'control-flow':
        return { color: palette.keyword, bold: true }

      case 'string':
      case 'char':
      case 'template-string':
      case 'attr-value':
      case 'regex':
      case 'url':
        return { color: palette.string }

      case 'number':
      case 'boolean':
      case 'constant':
      case 'symbol':
      case 'hexcode':
      case 'unit':
        return { color: palette.number }

      case 'function':
      case 'function-definition':
      case 'function-variable':
      case 'method':
      case 'macro':
        return { color: palette.function }

      case 'class-name':
      case 'builtin':
      case 'type-definition':
      case 'namespace':
      case 'tag':
      case 'selector':
      case 'annotation':
      case 'attribute':
      case 'lifetime-annotation':
        return { color: palette.type }

      case 'property':
      case 'property-access':
      case 'attr-name':
      case 'variable':
      case 'parameter':
      case 'key':
        return { color: palette.property }

      case 'operator':
      case 'entity':
      case 'arrow':
        return { color: palette.operator }

      case 'punctuation':
        return { color: palette.punctuation }

      case 'inserted':
      case 'inserted-sign':
        return { color: palette.inserted }

      case 'deleted':
      case 'deleted-sign':
        return { color: palette.deleted }

      default:
        break
    }
  }

  return { color: palette.plain }
}

function appendRun(runs: SelectableTextRun[], text: string, style: TokenStyle) {
  if (text.length === 0) return
  const prev = runs[runs.length - 1]
  if (
    prev &&
    prev.color === style.color &&
    Boolean(prev.bold) === Boolean(style.bold) &&
    Boolean(prev.italic) === Boolean(style.italic)
  ) {
    prev.text += text
    return
  }
  const run: SelectableTextRun = {
    text,
    color: style.color,
  }
  if (style.bold) run.bold = true
  if (style.italic) run.italic = true
  runs.push(run)
}

function flattenStream(
  stream: TokenStream,
  inherited: TokenStyle,
  palette: SyntaxThemeColors,
  out: SelectableTextRun[],
) {
  if (typeof stream === 'string') {
    appendRun(out, stream, inherited)
    return
  }
  if (Array.isArray(stream)) {
    for (const entry of stream) {
      flattenStream(entry, inherited, palette, out)
    }
    return
  }
  const token = stream as Token
  const nextStyle = styleForTokenType(token.type, token.alias, palette)
  const resolvedStyle: TokenStyle =
    nextStyle.color === palette.plain && !nextStyle.bold && !nextStyle.italic
      ? inherited
      : nextStyle
  flattenStream(token.content, resolvedStyle, palette, out)
}

/**
 * Synchronously tokenizes a code block with PrismJS and returns compact `SelectableTextRun[]`
 * mapped to the active light/dark syntax theme. Falls back to a single plain run for unknown
 * languages or oversized blocks.
 */
export function highlightCodeToRuns(
  code: string,
  language: string,
  palette: SyntaxThemeColors,
): SelectableTextRun[] {
  const safeCode = code.length > 0 ? code : ' '
  if (safeCode.length > MAX_HIGHLIGHT_CHARS) {
    return [{ text: safeCode, color: palette.plain }]
  }

  const grammar = getPrismGrammar(language)
  if (!grammar) {
    return [{ text: safeCode, color: palette.plain }]
  }

  try {
    const tokens = Prism.tokenize(safeCode, grammar)
    const runs: SelectableTextRun[] = []
    flattenStream(tokens, { color: palette.plain }, palette, runs)
    return runs.length > 0 ? runs : [{ text: safeCode, color: palette.plain }]
  } catch {
    return [{ text: safeCode, color: palette.plain }]
  }
}
