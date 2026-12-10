import { memo, useEffect, useMemo, useRef, useState } from 'react'
import { Clipboard } from 'app-clipboard'
import { HorizontalScrollView } from 'app-horizontalscroll'
import { SelectableText, type SelectableTextAlignment } from 'app-selectabletext'
import { Image, TapGestureRecognizer, Text, View } from 'nitro-ui-renderer'
import { ImageLoader } from 'nitro-ui-renderer/hybrids'
import {
  inlineRunsPlainLength,
  parseMarkdownBlocks,
  resolveInlineRuns,
  type MarkdownBlockNode,
  type TableAlign,
} from '../lib/markdownAst'
import { highlightCodeToRuns } from '../lib/syntaxHighlight'
import { useTheme, type ThemeColors } from '../theme'

const MAX_CACHED_IMAGE_LOADERS = 64
// Model output can reference arbitrary URLs; cap the download so one huge image
// cannot exhaust memory.
const MAX_REMOTE_IMAGE_BYTES = 12 * 1024 * 1024
const remoteImageLoaderCache = new Map<string, ImageLoader>()

function getCachedImageLoader(url: string): ImageLoader {
  const existing = remoteImageLoaderCache.get(url)
  if (existing) {
    return existing
  }
  const loader = new ImageLoader(async () => {
    const response = await fetch(url)
    if (!response.ok) {
      throw new Error(`Failed to load image (${response.status})`)
    }
    const declared = Number(response.headers.get('content-length') ?? '0')
    if (declared > MAX_REMOTE_IMAGE_BYTES) {
      throw new Error('Image too large')
    }
    const buffer = await response.arrayBuffer()
    if (buffer.byteLength > MAX_REMOTE_IMAGE_BYTES) {
      throw new Error('Image too large')
    }
    return buffer
  })
  if (remoteImageLoaderCache.size >= MAX_CACHED_IMAGE_LOADERS) {
    const oldestKey = remoteImageLoaderCache.keys().next().value
    if (oldestKey !== undefined) {
      remoteImageLoaderCache.delete(oldestKey)
    }
  }
  remoteImageLoaderCache.set(url, loader)
  return loader
}

function isHttpUrl(url: string): boolean {
  const lower = url.toLowerCase()
  return lower.startsWith('https://') || lower.startsWith('http://')
}

function headingFontSize(level: number): number {
  switch (level) {
    case 1:
      return 22
    case 2:
      return 19
    case 3:
      return 17
    case 4:
      return 16
    case 5:
      return 15
    default:
      return 14
  }
}

function headingLineHeight(level: number): number {
  switch (level) {
    case 1:
      return 28
    case 2:
      return 25
    case 3:
      return 23
    default:
      return 21
  }
}

function mapTableAlign(align: TableAlign | undefined): SelectableTextAlignment {
  switch (align) {
    case 'center':
      return 'center'
    case 'right':
      return 'end'
    default:
      return 'start'
  }
}

function bulletGlyph(depth: number): string {
  const mod = depth % 3
  if (mod === 0) return '•'
  if (mod === 1) return '◦'
  return '▪'
}

interface CodeBlockViewProps {
  language: string
  code: string
  incomplete: boolean
  colors: ThemeColors
}

const CodeBlockView = memo(function CodeBlockView({
  language,
  code,
  incomplete,
  colors,
}: CodeBlockViewProps) {
  const [copied, setCopied] = useState(false)
  const resetTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  const codeRef = useRef(code)
  codeRef.current = code

  useEffect(() => {
    return () => {
      if (resetTimerRef.current !== null) {
        clearTimeout(resetTimerRef.current)
        resetTimerRef.current = null
      }
    }
  }, [])

  const copyTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => {
      try {
        Clipboard.setString(codeRef.current)
        setCopied(true)
        if (resetTimerRef.current !== null) {
          clearTimeout(resetTimerRef.current)
        }
        resetTimerRef.current = setTimeout(() => {
          setCopied(false)
          resetTimerRef.current = null
        }, 1800)
      } catch {
        // Non-fatal clipboard failure
      }
    }
    return [tap]
  }, [])

  // While the fence is still streaming, plain-text layout is far cheaper than
  // tokenizing the same code over and over; full Prism highlighting kicks in
  // once the closing fence arrives.
  const highlightedRuns = useMemo(() => {
    if (incomplete) {
      return [{ text: code.length > 0 ? code : ' ', color: colors.syntax.plain }]
    }
    return highlightCodeToRuns(code, language, colors.syntax)
  }, [code, incomplete, language, colors.syntax])

  const headerLabel = language
    ? incomplete
      ? `${language} · streaming…`
      : language
    : incomplete
      ? 'code · streaming…'
      : 'code'

  return (
    <View
      layout={{ borderWidth: 1, overflow: 'hidden' }}
      style={{
        background: colors.codeBg,
        borderColor: colors.border,
        cornerRadius: 10,
      }}
    >
      <View
        layout={{
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'space-between',
          paddingHorizontal: 12,
          paddingVertical: 7,
          gap: 8,
        }}
        style={{ background: colors.codeHeaderBg }}
      >
        <Text fontSize={11} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
          {headerLabel}
        </Text>
        <View
          layout={{
            paddingHorizontal: 8,
            paddingVertical: 3,
            borderWidth: 1,
          }}
          style={{
            background: colors.surface,
            borderColor: copied ? colors.success : colors.border,
            cornerRadius: 6,
          }}
          gestureRecognizers={copyTap}
        >
          <Text
            fontSize={11}
            fontWeight="semibold"
            color={copied ? colors.success : colors.textMuted}
            numberOfLines={1}
            iosRenderer="core-text"
          >
            {copied ? 'Copied ✓' : 'Copy'}
          </Text>
        </View>
      </View>
      <View layout={{ height: 1 }} style={{ background: colors.border }} />
      <HorizontalScrollView
        showsHorizontalScrollIndicator
        contentLayout={{ paddingHorizontal: 12, paddingVertical: 10, minWidth: '100%' }}
      >
        <SelectableText
          runs={highlightedRuns}
          fontSize={13}
          lineHeight={19}
          color={colors.syntax.plain}
          monospace
          noWrap
        />
      </HorizontalScrollView>
    </View>
  )
})

interface TableBlockViewProps {
  block: Extract<MarkdownBlockNode, { kind: 'table' }>
  colors: ThemeColors
  textColor: number
}

const TableBlockView = memo(function TableBlockView({
  block,
  colors,
  textColor,
}: TableBlockViewProps) {
  const { columnWidths, totalTableWidth } = useMemo(() => {
    const colCount = Math.max(
      block.header.length,
      block.rows.reduce((max, row) => Math.max(max, row.length), 0),
    )
    const widths: number[] = []
    for (let col = 0; col < colCount; col++) {
      let maxChars = inlineRunsPlainLength(block.header[col] ?? [])
      for (const row of block.rows) {
        const len = inlineRunsPlainLength(row[col] ?? [])
        if (len > maxChars) maxChars = len
      }
      const estimated = Math.ceil(maxChars * 7.8) + 24
      widths.push(Math.min(240, Math.max(84, estimated)))
    }
    const dividers = Math.max(0, widths.length - 1)
    const minTableWidth = 332
    const sum = widths.reduce((acc, w) => acc + w, 0)
    const resolved =
      sum > 0 && sum + dividers < minTableWidth
        ? widths.map((w) => Math.floor((w * (minTableWidth - dividers)) / sum))
        : widths
    const total = resolved.reduce((acc, w) => acc + w, 0) + dividers
    return { columnWidths: resolved, totalTableWidth: total }
  }, [block.header, block.rows])

  // Resolve cell runs once per table content/theme instead of on every render.
  const headerCellRuns = useMemo(
    () =>
      block.header.map((specs) =>
        resolveInlineRuns(specs ?? [], colors, { baseColor: textColor }),
      ),
    [block.header, colors, textColor],
  )

  const bodyCellRuns = useMemo(
    () =>
      block.rows.map((row) =>
        row.map((specs) => resolveInlineRuns(specs ?? [], colors, { baseColor: textColor })),
      ),
    [block.rows, colors, textColor],
  )

  return (
    <View
      layout={{ borderWidth: 1, overflow: 'hidden' }}
      style={{
        background: colors.surface,
        borderColor: colors.border,
        cornerRadius: 10,
      }}
    >
      <HorizontalScrollView
        showsHorizontalScrollIndicator
        contentWidth={totalTableWidth}
        contentLayout={{ width: totalTableWidth, minWidth: '100%' }}
      >
        <View layout={{ width: totalTableWidth }}>
          <View
            layout={{ flexDirection: 'row', alignItems: 'stretch' }}
            style={{ background: colors.tableHeaderBg }}
          >
            {columnWidths.map((colWidth, colIdx) => {
              const cellRuns = headerCellRuns[colIdx] ?? []
              return (
                <View key={`th-${colIdx}`} layout={{ flexDirection: 'row', alignItems: 'stretch' }}>
                  <View
                    layout={{
                      width: colWidth,
                      paddingHorizontal: 10,
                      paddingVertical: 8,
                    }}
                  >
                    <SelectableText
                      runs={cellRuns.length > 0 ? cellRuns : [{ text: ' ' }]}
                      fontSize={13}
                      lineHeight={18}
                      fontWeight="semibold"
                      color={textColor}
                      linkColor={colors.link}
                      textAlign={mapTableAlign(block.align[colIdx])}
                    />
                  </View>
                  {colIdx < columnWidths.length - 1 ? (
                    <View layout={{ width: 1 }} style={{ background: colors.border }} />
                  ) : null}
                </View>
              )
            })}
          </View>

          {block.rows.map((_, rowIdx) => (
            <View key={`tr-${rowIdx}`}>
              <View layout={{ height: 1 }} style={{ background: colors.border }} />
              <View
                layout={{
                  flexDirection: 'row',
                  alignItems: 'stretch',
                }}
                style={{
                  background: rowIdx % 2 === 1 ? colors.tableRowAltBg : colors.surface,
                }}
              >
                {columnWidths.map((colWidth, colIdx) => {
                  const cellRuns = bodyCellRuns[rowIdx]?.[colIdx] ?? []
                  return (
                    <View
                      key={`td-${rowIdx}-${colIdx}`}
                      layout={{ flexDirection: 'row', alignItems: 'stretch' }}
                    >
                      <View
                        layout={{
                          width: colWidth,
                          paddingHorizontal: 10,
                          paddingVertical: 8,
                        }}
                      >
                        <SelectableText
                          runs={cellRuns.length > 0 ? cellRuns : [{ text: ' ' }]}
                          fontSize={13}
                          lineHeight={18}
                          color={textColor}
                          linkColor={colors.link}
                          textAlign={mapTableAlign(block.align[colIdx])}
                        />
                      </View>
                      {colIdx < columnWidths.length - 1 ? (
                        <View layout={{ width: 1 }} style={{ background: colors.border }} />
                      ) : null}
                    </View>
                  )
                })}
              </View>
            </View>
          ))}
        </View>
      </HorizontalScrollView>
    </View>
  )
})

interface ImageBlockViewProps {
  url: string
  alt: string
  colors: ThemeColors
}

const ImageBlockView = memo(function ImageBlockView({ url, alt, colors }: ImageBlockViewProps) {
  const canRenderRemote = isHttpUrl(url)
  const loader = useMemo(() => (canRenderRemote ? getCachedImageLoader(url) : null), [canRenderRemote, url])

  if (!loader) {
    return (
      <SelectableText
        runs={[{ text: alt || url, href: url, color: colors.link }]}
        fontSize={14}
        lineHeight={20}
        color={colors.link}
        linkColor={colors.link}
      />
    )
  }

  return (
    <View
      layout={{ borderWidth: 1, overflow: 'hidden' }}
      style={{
        background: colors.surfaceMuted,
        borderColor: colors.border,
        cornerRadius: 10,
      }}
    >
      <Image
        image={loader}
        recyclingKey={url}
        androidEnableHardwareBitmap
        resizeMode="contain"
        layout={{ width: '100%', height: 200 }}
      />
      {alt.length > 0 ? (
        <View>
          <View layout={{ height: 1 }} style={{ background: colors.border }} />
          <View
            layout={{ paddingHorizontal: 10, paddingVertical: 6 }}
            style={{ background: colors.surface }}
          >
            <SelectableText fontSize={12} lineHeight={16} color={colors.textMuted}>
              {alt}
            </SelectableText>
          </View>
        </View>
      ) : null}
    </View>
  )
})

interface MarkdownBlockViewProps {
  block: MarkdownBlockNode
  index: number
  colors: ThemeColors
  textColor: number
  depth: number
  muted: boolean
  strikeAll?: boolean
}

const MarkdownBlockView = memo(
  function MarkdownBlockView({
    block,
    index,
    colors,
    textColor,
    depth,
    muted,
    strikeAll = false,
  }: MarkdownBlockViewProps) {
    const effectiveTextColor = muted ? colors.textMuted : textColor

    // Hooks must run unconditionally: resolve heading/paragraph runs up front so
    // re-renders with unchanged inputs reuse the same run arrays (NitroUI's
    // `arePropArraysEqual` then skips native updates).
    const resolvedInlineRuns = useMemo(() => {
      if (block.kind === 'heading' || block.kind === 'paragraph') {
        return resolveInlineRuns(block.runs, colors, {
          baseColor: effectiveTextColor,
          strikeAll,
        })
      }
      return null
    }, [block, colors, effectiveTextColor, strikeAll])

    if (block.kind === 'heading') {
      return (
        <SelectableText
          runs={resolvedInlineRuns ?? []}
          fontSize={headingFontSize(block.level)}
          lineHeight={headingLineHeight(block.level)}
          fontWeight="bold"
          color={effectiveTextColor}
          linkColor={colors.link}
          layout={{ marginTop: index === 0 ? 0 : 4 }}
        />
      )
    }

    if (block.kind === 'code') {
      return (
        <CodeBlockView
          language={block.language}
          code={block.code}
          incomplete={block.incomplete}
          colors={colors}
        />
      )
    }

    if (block.kind === 'blockquote') {
      return (
        <View layout={{ flexDirection: 'row', gap: 10, paddingVertical: 2 }}>
          <View
            layout={{ width: 3 }}
            style={{ background: colors.blockquoteBar, cornerRadius: 2 }}
          />
          <View layout={{ flex: 1, gap: 6 }}>
            {block.blocks.map((child, childIdx) => (
              <MarkdownBlockView
                key={`bq-${childIdx}`}
                block={child}
                index={childIdx}
                colors={colors}
                textColor={textColor}
                depth={depth + 1}
                muted
              />
            ))}
          </View>
        </View>
      )
    }

    if (block.kind === 'list') {
      return (
        <View layout={{ gap: 5, paddingLeft: depth > 0 ? 4 : 0 }}>
          {block.items.map((item, itemIdx) => {
            const marker = block.ordered ? `${block.start + itemIdx}.` : bulletGlyph(depth)
            return (
              <View
                key={`li-${itemIdx}`}
                layout={{ flexDirection: 'row', alignItems: 'flex-start', gap: 8 }}
              >
                {item.task ? (
                  <View
                    layout={{
                      width: 17,
                      height: 17,
                      marginTop: 2,
                      alignItems: 'center',
                      justifyContent: 'center',
                      borderWidth: 1.5,
                    }}
                    style={{
                      background: item.checked ? colors.success : colors.surface,
                      borderColor: item.checked ? colors.success : colors.border,
                      cornerRadius: 4,
                    }}
                  >
                    {item.checked ? (
                      <Text fontSize={11} fontWeight="bold" color={0xffffffff} numberOfLines={1} iosRenderer="core-text">
                        ✓
                      </Text>
                    ) : null}
                  </View>
                ) : (
                  <Text
                    fontSize={15}
                    lineHeight={22}
                    color={colors.textMuted}
                    numberOfLines={1}
                    iosRenderer="core-text"
                    layout={{ minWidth: block.ordered ? 20 : 12 }}
                  >
                    {marker}
                  </Text>
                )}

                <View layout={{ flex: 1, gap: 5 }}>
                  {item.blocks.map((child, childIdx) => (
                    <MarkdownBlockView
                      key={`lib-${childIdx}`}
                      block={child}
                      index={childIdx}
                      colors={colors}
                      textColor={textColor}
                      depth={depth + 1}
                      muted={muted || (item.task && item.checked)}
                      strikeAll={item.task && item.checked && child.kind === 'paragraph'}
                    />
                  ))}
                </View>
              </View>
            )
          })}
        </View>
      )
    }

    if (block.kind === 'table') {
      return <TableBlockView block={block} colors={colors} textColor={effectiveTextColor} />
    }

    if (block.kind === 'image') {
      return <ImageBlockView url={block.url} alt={block.alt} colors={colors} />
    }

    if (block.kind === 'hr') {
      return (
        <View
          layout={{ height: 1, marginVertical: 4 }}
          style={{ background: colors.border }}
        />
      )
    }

    return (
      <SelectableText
        runs={resolvedInlineRuns ?? []}
        fontSize={15}
        lineHeight={22}
        color={effectiveTextColor}
        linkColor={colors.link}
      />
    )
  },
  (prev, next) =>
    prev.block.raw === next.block.raw &&
    prev.block.kind === next.block.kind &&
    prev.index === next.index &&
    prev.colors === next.colors &&
    prev.textColor === next.textColor &&
    prev.depth === next.depth &&
    prev.muted === next.muted &&
    prev.strikeAll === next.strikeAll,
)

export interface MarkdownViewProps {
  content: string
  textColor?: number
  isStreaming?: boolean
}

export const MarkdownView = memo(function MarkdownView({
  content,
  textColor,
  isStreaming = false,
}: MarkdownViewProps) {
  const { colors } = useTheme()
  const resolvedTextColor = textColor ?? colors.text
  const blocks = useMemo(
    () => parseMarkdownBlocks(content, isStreaming),
    [content, isStreaming],
  )

  return (
    <View layout={{ gap: 8 }}>
      {blocks.map((block, index) => (
        <MarkdownBlockView
          key={`${block.kind}-${index}`}
          block={block}
          index={index}
          colors={colors}
          textColor={resolvedTextColor}
          depth={0}
          muted={false}
        />
      ))}
    </View>
  )
})
