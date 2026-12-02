import { useMemo } from 'react'
import { SelectableText } from 'app-selectabletext'
import { Text, View } from 'nitro-ui-renderer'
import { useTheme } from '../theme'

type MarkdownBlock =
  | { kind: 'heading'; level: number; text: string }
  | { kind: 'code'; language: string; code: string; incomplete: boolean }
  | { kind: 'blockquote'; text: string }
  | { kind: 'list'; items: { marker: string; text: string }[] }
  | { kind: 'rule' }
  | { kind: 'paragraph'; text: string }

function cleanInlineMarkdown(raw: string): string {
  return raw
    .replace(/\[([^\]]+)\]\(([^)]+)\)/g, '$1 ($2)')
    .replace(/\*\*\*([^*]+)\*\*\*/g, '$1')
    .replace(/\*\*([^*]+)\*\*/g, '$1')
    .replace(/__([^_]+)__/g, '$1')
    .replace(/`([^`]+)`/g, '$1')
}

function parseMarkdown(source: string): MarkdownBlock[] {
  const lines = source.replace(/\r\n/g, '\n').split('\n')
  const blocks: MarkdownBlock[] = []

  let i = 0
  while (i < lines.length) {
    const line = lines[i] ?? ''
    const trimmed = line.trim()

    if (trimmed.length === 0) {
      i += 1
      continue
    }

    // Fenced code block (also handles unclosed fences while streaming)
    const fenceMatch = /^```([^\s`]*)\s*$/.exec(trimmed)
    if (fenceMatch) {
      const language = fenceMatch[1] ?? ''
      const codeLines: string[] = []
      let closed = false
      i += 1
      while (i < lines.length) {
        const current = lines[i] ?? ''
        if (/^```\s*$/.test(current.trim())) {
          closed = true
          i += 1
          break
        }
        codeLines.push(current)
        i += 1
      }
      blocks.push({
        kind: 'code',
        language,
        code: codeLines.join('\n'),
        incomplete: !closed,
      })
      continue
    }

    // Horizontal rule
    if (/^(-{3,}|\*{3,}|_{3,})$/.test(trimmed)) {
      blocks.push({ kind: 'rule' })
      i += 1
      continue
    }

    // Heading
    const headingMatch = /^(#{1,6})\s+(.+)$/.exec(trimmed)
    if (headingMatch) {
      blocks.push({
        kind: 'heading',
        level: headingMatch[1]?.length ?? 1,
        text: cleanInlineMarkdown(headingMatch[2] ?? ''),
      })
      i += 1
      continue
    }

    // Blockquote
    if (trimmed.startsWith('>')) {
      const quoteLines: string[] = []
      while (i < lines.length) {
        const cur = (lines[i] ?? '').trim()
        if (!cur.startsWith('>')) break
        quoteLines.push(cur.replace(/^>\s?/, ''))
        i += 1
      }
      blocks.push({
        kind: 'blockquote',
        text: cleanInlineMarkdown(quoteLines.join('\n')),
      })
      continue
    }

    // Bullet or numbered list
    const listMatch = /^([-*+]|\d+\.)\s+(.+)$/.exec(trimmed)
    if (listMatch) {
      const items: { marker: string; text: string }[] = []
      while (i < lines.length) {
        const curTrimmed = (lines[i] ?? '').trim()
        const match = /^([-*+]|\d+\.)\s+(.+)$/.exec(curTrimmed)
        if (!match) break
        const rawMarker = match[1] ?? '-'
        const marker = /^\d+\.$/.test(rawMarker) ? rawMarker : '•'
        items.push({
          marker,
          text: cleanInlineMarkdown(match[2] ?? ''),
        })
        i += 1
      }
      blocks.push({ kind: 'list', items })
      continue
    }

    // Paragraph
    const paraLines: string[] = []
    while (i < lines.length) {
      const cur = lines[i] ?? ''
      const curTrimmed = cur.trim()
      if (
        curTrimmed.length === 0 ||
        /^```/.test(curTrimmed) ||
        /^#{1,6}\s+/.test(curTrimmed) ||
        curTrimmed.startsWith('>') ||
        /^([-*+]|\d+\.)\s+/.test(curTrimmed) ||
        /^(-{3,}|\*{3,}|_{3,})$/.test(curTrimmed)
      ) {
        break
      }
      paraLines.push(cur)
      i += 1
    }
    blocks.push({
      kind: 'paragraph',
      text: cleanInlineMarkdown(paraLines.join('\n')),
    })
  }

  return blocks
}

interface MarkdownViewProps {
  content: string
  textColor?: number
}

export function MarkdownView({ content, textColor }: MarkdownViewProps) {
  const { colors } = useTheme()
  const resolvedTextColor = textColor ?? colors.text
  const blocks = useMemo(() => parseMarkdown(content), [content])

  return (
    <View layout={{ gap: 8 }}>
      {blocks.map((block, index) => {
        if (block.kind === 'heading') {
          const fontSize = block.level === 1 ? 20 : block.level === 2 ? 18 : 16
          return (
            <SelectableText
              key={`h-${index}`}
              fontSize={fontSize}
              fontWeight="bold"
              color={resolvedTextColor}
              layout={{ marginTop: index === 0 ? 0 : 4 }}
            >
              {block.text}
            </SelectableText>
          )
        }

        if (block.kind === 'code') {
          const headerLabel = block.language
            ? block.incomplete
              ? `${block.language} · streaming…`
              : block.language
            : block.incomplete
              ? 'code · streaming…'
              : 'code'
          return (
            <View
              key={`c-${index}`}
              layout={{ borderWidth: 1, overflow: 'hidden' }}
              style={{
                background: colors.surfaceMuted,
                borderColor: colors.border,
                cornerRadius: 10,
              }}
            >
              <View
                layout={{
                  paddingHorizontal: 10,
                  paddingVertical: 6,
                }}
              >
                <Text fontSize={11} fontWeight="semibold" color={colors.textMuted}>
                  {headerLabel}
                </Text>
              </View>
              <View layout={{ height: 1 }} style={{ background: colors.border }} />
              <View layout={{ padding: 10 }}>
                <SelectableText fontSize={13} lineHeight={18} color={colors.text} monospace>
                  {block.code.length > 0 ? block.code : ' '}
                </SelectableText>
              </View>
            </View>
          )
        }

        if (block.kind === 'blockquote') {
          return (
            <View
              key={`q-${index}`}
              layout={{ flexDirection: 'row', gap: 10, paddingVertical: 2 }}
            >
              <View
                layout={{ width: 3 }}
                style={{ background: colors.border, cornerRadius: 2 }}
              />
              <SelectableText
                fontSize={14}
                lineHeight={20}
                color={colors.textMuted}
                layout={{ flex: 1 }}
              >
                {block.text}
              </SelectableText>
            </View>
          )
        }

        if (block.kind === 'list') {
          return (
            <View key={`l-${index}`} layout={{ gap: 4 }}>
              {block.items.map((item, itemIdx) => (
                <View
                  key={`li-${index}-${itemIdx}`}
                  layout={{ flexDirection: 'row', alignItems: 'flex-start', gap: 8 }}
                >
                  <Text fontSize={15} lineHeight={21} color={colors.textMuted}>
                    {item.marker}
                  </Text>
                  <SelectableText
                    fontSize={15}
                    lineHeight={21}
                    color={resolvedTextColor}
                    layout={{ flex: 1 }}
                  >
                    {item.text}
                  </SelectableText>
                </View>
              ))}
            </View>
          )
        }

        if (block.kind === 'rule') {
          return (
            <View
              key={`r-${index}`}
              layout={{ height: 1, marginVertical: 4 }}
              style={{ background: colors.border }}
            />
          )
        }

        return (
          <SelectableText key={`p-${index}`} fontSize={15} lineHeight={21} color={resolvedTextColor}>
            {block.text}
          </SelectableText>
        )
      })}
    </View>
  )
}
