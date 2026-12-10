import { memo, useEffect, useMemo, useState } from 'react'
import { ThinkingOrbView } from 'app-thinkingorb'
import { Text, View } from 'nitro-ui-renderer'
import {
  useStreamLive,
  useStreamTool,
  useStreamToolExpanded,
  type SessionStreamStore,
} from '../api/stream'
import type { LiveToolCall } from '../api/types'
import { formatElapsedSince } from '../lib/duration'
import { orbStateForTool } from '../lib/profileAvatar'
import {
  filterUncommittedLiveToolCalls,
  formatToolBody,
  summarizeToolCall,
} from '../lib/tools'
import { useTheme, type ThemeColors } from '../theme'
import { CollapsibleBlock } from './CollapsibleBlock'
import { MarkdownView } from './MarkdownView'
import { ToolIcon } from './ToolIcon'

/** Status dot colour shared by every tool block variant. */
function toolStatusColor(status: string, colors: ThemeColors): number {
  if (status === 'error') return colors.error
  if (status === 'done') return colors.success
  return colors.warning
}

// --- Live elapsed timer -------------------------------------------------------

export interface LiveElapsedTimerProps {
  startedAt: string | null
  isRunning: boolean
  color: number
}

/**
 * Owns the 1-second tick for the live turn timer. Keeping `now` here isolates
 * the interval so neither the chat screen, the list data source, the markdown
 * view nor any collapsible block re-renders every second.
 */
export const LiveElapsedTimer = memo(function LiveElapsedTimer({
  startedAt,
  isRunning,
  color,
}: LiveElapsedTimerProps) {
  const active = isRunning && startedAt !== null
  const [now, setNow] = useState(() => Date.now())

  useEffect(() => {
    if (!active) return undefined
    setNow(Date.now())
    const interval = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(interval)
  }, [active])

  if (!active || startedAt === null) return null

  const parsed = Date.parse(startedAt)
  const label = formatElapsedSince(Number.isNaN(parsed) ? now : parsed, now)

  return (
    <Text
      fontSize={12}
      color={color}
      numberOfLines={1}
      iosRenderer="core-text"
      layout={{ marginTop: 6 }}
    >
      {label}
    </Text>
  )
})

// --- Live tool block ----------------------------------------------------------

export interface LiveToolBlockProps {
  store: SessionStreamStore
  toolId: string
  fallbackTool: LiveToolCall
}

/**
 * One live tool call, subscribed to its own slice of the store so output chunks
 * of an expanded tool never re-render the rest of the live row.
 */
export const LiveToolBlock = memo(function LiveToolBlock({
  store,
  toolId,
  fallbackTool,
}: LiveToolBlockProps) {
  const { colors } = useTheme()
  const liveTool = useStreamTool(store, toolId)
  const expanded = useStreamToolExpanded(store, toolId)
  const tool = liveTool ?? fallbackTool

  return (
    <CollapsibleBlock
      title={summarizeToolCall(tool.name, tool.arguments)}
      subtitle={tool.status}
      statusColor={toolStatusColor(tool.status, colors)}
      leading={
        tool.status === 'running' ? (
          <ThinkingOrbView
            state={orbStateForTool(tool.name)}
            size={14}
            layout={{ width: 14, height: 14 }}
          />
        ) : (
          <ToolIcon name={tool.name} isError={tool.status === 'error'} />
        )
      }
      content={() => formatToolBody(tool.arguments, tool.output)}
      monospace
      open={expanded}
      onToggle={() => store.setToolExpanded(toolId, !expanded)}
    />
  )
})

// --- Committed (still streaming) tool block -----------------------------------

export interface CommittedPendingToolBlockProps {
  store: SessionStreamStore
  call: { id: string; name: string; arguments: unknown }
  open: boolean
  onToggle: () => void
}

/**
 * Tool call of a committed assistant message that has no persisted
 * `tool_result` yet (its result is still streaming). Subscribing here keeps the
 * committed rows independent from `stream.toolCalls`: opening the block flushes
 * the buffered `tool_output` chunks into it.
 */
export const CommittedPendingToolBlock = memo(function CommittedPendingToolBlock({
  store,
  call,
  open,
  onToggle,
}: CommittedPendingToolBlockProps) {
  const { colors } = useTheme()
  const live = useStreamTool(store, call.id)

  // The store only reveals expanded tool output: mirror the block state so a
  // pending call opened mid-run receives its streamed chunks.
  useEffect(() => {
    store.setToolExpanded(call.id, open)
  }, [store, call.id, open])

  const status = live?.status ?? 'pending'
  const output = live?.output ?? ''

  return (
    <CollapsibleBlock
      title={summarizeToolCall(call.name, call.arguments)}
      subtitle={status}
      statusColor={toolStatusColor(status, colors)}
      leading={
        status === 'running' ? (
          <ThinkingOrbView
            state={orbStateForTool(call.name)}
            size={14}
            layout={{ width: 14, height: 14 }}
          />
        ) : (
          <ToolIcon name={call.name} isError={status === 'error'} />
        )
      }
      content={() => formatToolBody(call.arguments, output)}
      monospace
      open={open}
      onToggle={onToggle}
    />
  )
})

// --- Live assistant row -------------------------------------------------------

export interface LiveAssistantRowProps {
  store: SessionStreamStore
  committedToolCallIds: ReadonlySet<string>
  initialRunStartedAt: string | null
}

/**
 * The streaming assistant cell. It subscribes to the live snapshot itself, so
 * token deltas only re-render this row instead of the whole chat screen / list.
 */
export const LiveAssistantRow = memo(function LiveAssistantRow({
  store,
  committedToolCallIds,
  initialRunStartedAt,
}: LiveAssistantRowProps) {
  const { colors } = useTheme()
  const live = useStreamLive(store)

  const uncommittedTools = useMemo(
    () => filterUncommittedLiveToolCalls(live.toolCalls, committedToolCallIds),
    [live.toolCalls, committedToolCallIds],
  )

  const isThinkingActive = live.isRunning && !live.thinkingDone
  // No ticking char counter while collapsed and still thinking: the store keeps
  // `thinkingChars` at 0 until the phase ends (or the block is expanded).
  const thinkingSubtitle =
    (live.thinkingExpanded || live.thinkingDone) && live.thinkingChars > 0
      ? `${live.thinkingChars} chars`
      : undefined

  return (
    <View layout={{ paddingHorizontal: 16, paddingVertical: 8, alignItems: 'stretch' }}>
      {live.hasThinking ? (
        <CollapsibleBlock
          title={isThinkingActive ? 'Thinking…' : 'Thought'}
          subtitle={thinkingSubtitle}
          statusColor={isThinkingActive ? colors.warning : colors.success}
          leading={
            isThinkingActive ? (
              <ThinkingOrbView state="composing" size={14} layout={{ width: 14, height: 14 }} />
            ) : undefined
          }
          content={live.thinking}
          open={live.thinkingExpanded}
          onToggle={() => store.setThinkingExpanded(!live.thinkingExpanded)}
        />
      ) : null}

      {uncommittedTools.map((tool) => (
        <LiveToolBlock key={`tool-${tool.id}`} store={store} toolId={tool.id} fallbackTool={tool} />
      ))}

      {live.text.length > 0 ? (
        <MarkdownView content={live.text} isStreaming={live.isRunning} />
      ) : live.isRunning && !live.hasThinking && uncommittedTools.length === 0 ? (
        // Single idle indicator: the thinking block or a running tool already
        // shows its own orb, so never stack a second one.
        <View layout={{ flexDirection: 'row', alignItems: 'center', gap: 8, marginTop: 2 }}>
          <ThinkingOrbView state="composing" size={14} layout={{ width: 14, height: 14 }} />
          <Text fontSize={14} color={colors.textMuted} iosRenderer="label">
            {live.activeModel ? `Running (${live.activeModel})…` : 'Thinking…'}
          </Text>
        </View>
      ) : null}

      <LiveElapsedTimer
        startedAt={live.runStartedAt ?? initialRunStartedAt}
        isRunning={live.isRunning}
        color={colors.textMuted}
      />
    </View>
  )
})
