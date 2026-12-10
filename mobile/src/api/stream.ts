import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { settingsStorage, tokenStorage } from '../storage'
import { normalizeServerUrl, reportUnauthorized } from './client'
import type {
  LiveStreamState,
  LiveToolCall,
  SessionEvent,
  StreamLiveSnapshot,
  StreamMetaSnapshot,
} from './types'

export type {
  LiveStreamState,
  LiveToolCall,
  StreamLiveSnapshot,
  StreamMetaSnapshot,
} from './types'

/**
 * Coalesce visible delta flushes to at most one snapshot update per interval
 * (leading + trailing), so the UI re-renders ~10x/s instead of per token.
 */
export const DELTA_FLUSH_MS = 100

/** Flush immediately once coalesced deltas grow past this (huge bursts). */
const MAX_PENDING_CHARS = 64_000

export interface SessionEventApplyResult {
  onMessageCommitted?: boolean
  onQueueChanged?: boolean
  onRunSettled?: boolean
  sessionUpdated?: Extract<SessionEvent, { type: 'session_updated' }>
  sessionDeleted?: Extract<SessionEvent, { type: 'session_deleted' }>
}

function metaSnapshotsEqual(a: StreamMetaSnapshot, b: StreamMetaSnapshot): boolean {
  return (
    a.connected === b.connected &&
    a.isRunning === b.isRunning &&
    a.activeRunId === b.activeRunId &&
    a.activeModel === b.activeModel &&
    a.hasLiveContent === b.hasLiveContent &&
    a.error === b.error &&
    a.runStartedAt === b.runStartedAt &&
    a.lastCompletion === b.lastCompletion
  )
}

function liveSnapshotsEqual(a: StreamLiveSnapshot, b: StreamLiveSnapshot): boolean {
  return (
    a.isRunning === b.isRunning &&
    a.activeModel === b.activeModel &&
    a.runStartedAt === b.runStartedAt &&
    a.hasThinking === b.hasThinking &&
    a.thinkingDone === b.thinkingDone &&
    a.thinkingChars === b.thinkingChars &&
    a.thinking === b.thinking &&
    a.thinkingExpanded === b.thinkingExpanded &&
    a.text === b.text &&
    a.toolCalls === b.toolCalls
  )
}

/**
 * Framework-agnostic store for one session's SSE stream. Deltas are buffered
 * in raw memory and only propagated to immutable snapshots through throttled
 * flushes. Collapsed thinking / collapsed tool output never touch snapshots:
 * their deltas accumulate silently and are revealed only on expand or on the
 * next structural event, so a collapsed block costs zero re-renders.
 *
 * Zero React dependencies inside the class: unit-testable with bun:test.
 */
export class SessionStreamStore {
  private readonly flushIntervalMs: number

  private readonly metaListeners = new Set<() => void>()
  private readonly liveListeners = new Set<() => void>()
  private readonly toolListeners = new Map<string, Set<() => void>>()

  // --- meta state -----------------------------------------------------------
  private connected = false
  private isRunning = false
  private activeRunId: string | null = null
  private activeModel: string | null = null
  private hasLiveContent = false
  private error: string | null = null
  private runStartedAt: string | null = null
  private lastCompletion: { runId: string; durationMs: number } | null = null

  // --- raw turn content (source of truth for the live block) ----------------
  private rawThinking = ''
  private rawText = ''
  private toolOrder: string[] = []
  private readonly toolMap = new Map<string, LiveToolCall>()
  private readonly rawToolOutputs = new Map<string, string>()
  private hasThinking = false
  private thinkingDone = false
  private thinkingExpanded = false
  private readonly expandedTools = new Set<string>()
  /** Frozen after `message_committed` (assistant) until acked or next turn. */
  private lastCommittedAssistantId: string | null = null

  // --- coalesced delta buffers ----------------------------------------------
  private pendingThinking = ''
  private pendingText = ''
  private readonly pendingToolOutput = new Map<string, string>()
  private pendingRunId: string | null = null
  private flushTimer: ReturnType<typeof setTimeout> | null = null
  private lastFlushAt = 0

  // --- immutable snapshots (stable between notifications) -------------------
  private metaSnapshot: StreamMetaSnapshot
  private liveSnapshot: StreamLiveSnapshot
  private toolCallsCache: LiveToolCall[] | null = null

  constructor(options?: { flushIntervalMs?: number }) {
    this.flushIntervalMs = options?.flushIntervalMs ?? DELTA_FLUSH_MS
    this.metaSnapshot = this.buildMetaSnapshot()
    this.liveSnapshot = this.buildLiveSnapshot()
  }

  // --- subscriptions (stable references for React.useSyncExternalStore) -----

  getMetaSnapshot = (): StreamMetaSnapshot => this.metaSnapshot

  getLiveSnapshot = (): StreamLiveSnapshot => this.liveSnapshot

  getToolSnapshot = (toolId: string): LiveToolCall | undefined => this.toolMap.get(toolId)

  /** Full raw thinking text, even while collapsed (snapshot hides it). */
  getThinkingText = (): string => this.rawThinking

  subscribeMeta = (listener: () => void): (() => void) => {
    this.metaListeners.add(listener)
    return () => {
      this.metaListeners.delete(listener)
    }
  }

  subscribeLive = (listener: () => void): (() => void) => {
    this.liveListeners.add(listener)
    return () => {
      this.liveListeners.delete(listener)
    }
  }

  subscribeTool = (toolId: string, listener: () => void): (() => void) => {
    let listeners = this.toolListeners.get(toolId)
    if (!listeners) {
      listeners = new Set()
      this.toolListeners.set(toolId, listeners)
    }
    listeners.add(listener)
    return () => {
      const set = this.toolListeners.get(toolId)
      if (!set) return
      set.delete(listener)
      if (set.size === 0) this.toolListeners.delete(toolId)
    }
  }

  // --- controls -------------------------------------------------------------

  /** Reveal/hide the thinking text in the live snapshot. */
  setThinkingExpanded(expanded: boolean): void {
    const changed = this.thinkingExpanded !== expanded
    let revealed = false
    if (this.pendingThinking.length > 0) {
      this.rawThinking += this.pendingThinking
      this.pendingThinking = ''
      revealed = true
    }
    this.thinkingExpanded = expanded
    if (changed || revealed) this.emitLive()
  }

  /** Reveal/hide one tool's streaming output. */
  setToolExpanded(toolId: string, expanded: boolean): void {
    const was = this.expandedTools.has(toolId)
    if (expanded) this.expandedTools.add(toolId)
    else this.expandedTools.delete(toolId)
    if (expanded === was) return
    if (expanded) {
      const pending = this.pendingToolOutput.get(toolId)
      if (pending !== undefined && pending.length > 0) {
        this.pendingToolOutput.delete(toolId)
        this.rawToolOutputs.set(toolId, (this.rawToolOutputs.get(toolId) ?? '') + pending)
      }
      const tool = this.toolMap.get(toolId)
      if (tool) {
        const raw = this.rawToolOutputs.get(toolId) ?? ''
        if (tool.output !== raw) {
          this.toolMap.set(toolId, { ...tool, output: raw })
          this.invalidateToolCalls()
        }
      }
    }
    this.emitTool(toolId)
  }

  isToolExpanded(toolId: string): boolean {
    return this.expandedTools.has(toolId)
  }

  /**
   * Mark a freshly sent run as active without reconnecting SSE (the
   * `run_started` event will replay through the stream right after).
   */
  seedActiveRun(runId: string, startedAt?: string | null): void {
    this.isRunning = true
    this.activeRunId = runId
    this.runStartedAt = startedAt ?? null
    this.hasLiveContent = true
    this.emitMeta()
    this.emitLive()
  }

  setConnected(connected: boolean): void {
    if (this.connected === connected) return
    this.connected = connected
    this.emitMeta()
  }

  setError(error: string | null): void {
    if (this.error === error) return
    this.error = error
    this.emitMeta()
  }

  /**
   * Clear the turn buffers frozen by the last assistant `message_committed`
   * once that message actually rendered (the settle/refresh refetch). Still
   * uncommitted tool calls of a running run are kept.
   */
  ackCommittedMessages(messageIds: ReadonlySet<string>): void {
    const committed = this.lastCommittedAssistantId
    if (committed === null || !messageIds.has(committed)) return
    this.lastCommittedAssistantId = null
    this.rawThinking = ''
    this.rawText = ''
    this.pendingThinking = ''
    this.hasThinking = false
    this.thinkingDone = false
    this.emitLive()
  }

  /**
   * After a run settles and its refresh finished, drop any frozen live
   * content so the live block disappears (the committed messages took over).
   */
  clearSettledLive(): void {
    if (this.isRunning) return
    this.rawThinking = ''
    this.rawText = ''
    this.toolOrder = []
    this.toolMap.clear()
    this.rawToolOutputs.clear()
    this.pendingThinking = ''
    this.pendingText = ''
    this.pendingToolOutput.clear()
    this.cancelFlushTimer()
    this.lastCommittedAssistantId = null
    this.hasThinking = false
    this.thinkingDone = false
    this.hasLiveContent = false
    this.invalidateToolCalls()
    this.emitMeta()
    this.emitLive()
    this.notifyAllTools()
  }

  /** Reset the whole store (session/profile switch). */
  reset(initial?: {
    activeRunId?: string | null
    runStartedAt?: string | null
    keepLastCompletion?: boolean
  }): void {
    this.resetTurn()
    this.thinkingExpanded = false
    this.expandedTools.clear()
    const activeRunId = initial?.activeRunId ?? null
    this.connected = false
    this.isRunning = activeRunId !== null
    this.activeRunId = activeRunId
    this.activeModel = null
    this.hasLiveContent = activeRunId !== null
    this.error = null
    this.runStartedAt = activeRunId !== null ? (initial?.runStartedAt ?? null) : null
    if (initial?.keepLastCompletion !== true) this.lastCompletion = null
    this.lastFlushAt = 0
    this.emitMeta()
    this.emitLive()
  }

  dispose(): void {
    this.cancelFlushTimer()
  }

  // --- event application ----------------------------------------------------

  /**
   * Pure event handler: applies one SSE event to the store. The hook layer
   * stays responsible for seq/dedup, run filtering and callback wiring.
   */
  applyEvent(ev: SessionEvent): SessionEventApplyResult {
    const result: SessionEventApplyResult = {}
    switch (ev.type) {
      case 'run_started': {
        this.flushPending()
        this.resetTurn()
        this.thinkingExpanded = false
        this.expandedTools.clear()
        this.connected = true
        this.isRunning = true
        this.activeRunId = ev.run_id
        this.activeModel = ev.model
        this.error = null
        this.runStartedAt = ev.timestamp
        this.hasLiveContent = true
        this.emitMeta()
        this.emitLive()
        break
      }
      case 'thinking_delta': {
        if (this.lastCommittedAssistantId !== null) this.resetTurn()
        if (!this.thinkingExpanded) {
          this.rawThinking += ev.delta
          if (!this.hasThinking) {
            // First thinking token of the turn: exactly one meta+live update.
            this.hasThinking = true
            this.isRunning = true
            this.activeRunId = ev.run_id
            this.hasLiveContent = true
            this.emitMeta()
            this.emitLive()
          }
          // Subsequent collapsed deltas accumulate in raw memory only: no timer,
          // no new snapshots, no notifications until expanded or thinking finishes.
          break
        }
        if (!this.hasThinking) {
          this.hasThinking = true
          this.isRunning = true
          this.activeRunId = ev.run_id
          this.hasLiveContent = true
          this.emitMeta()
        }
        this.pendingThinking += ev.delta
        this.pendingRunId = ev.run_id
        const flushed = this.scheduleFlush()
        if (!flushed) this.emitLive()
        break
      }
      case 'text_delta': {
        const fresh = this.lastCommittedAssistantId !== null
        if (fresh) this.resetTurn()
        let transitioned = false
        if (this.hasThinking && !this.thinkingDone) {
          this.thinkingDone = true
          transitioned = true
        }
        this.pendingText += ev.delta
        this.pendingRunId = ev.run_id
        const flushed = this.scheduleFlush()
        if ((transitioned || fresh) && !flushed) this.emitLive()
        break
      }
      case 'tool_started': {
        this.flushPending()
        if (this.lastCommittedAssistantId !== null) this.resetTurn()
        let metaChanged = false
        if (this.hasThinking && !this.thinkingDone) this.thinkingDone = true
        if (!this.isRunning || this.activeRunId !== ev.run_id || !this.hasLiveContent) {
          this.isRunning = true
          this.activeRunId = ev.run_id
          this.hasLiveContent = true
          metaChanged = true
        }
        this.toolMap.set(ev.tool_call_id, {
          id: ev.tool_call_id,
          name: ev.name,
          arguments: ev.arguments,
          output: '',
          status: 'running',
        })
        this.toolOrder = [...this.toolOrder.filter((id) => id !== ev.tool_call_id), ev.tool_call_id]
        this.rawToolOutputs.set(ev.tool_call_id, '')
        this.pendingToolOutput.delete(ev.tool_call_id)
        this.invalidateToolCalls()
        if (metaChanged) this.emitMeta()
        this.emitLive()
        this.emitTool(ev.tool_call_id)
        break
      }
      case 'tool_output': {
        if (!this.expandedTools.has(ev.tool_call_id)) {
          // Collapsed: accumulate in raw memory only. No timer, no snapshots,
          // no notifications until the block is expanded.
          this.rawToolOutputs.set(
            ev.tool_call_id,
            (this.rawToolOutputs.get(ev.tool_call_id) ?? '') + ev.chunk,
          )
          break
        }
        this.pendingToolOutput.set(
          ev.tool_call_id,
          (this.pendingToolOutput.get(ev.tool_call_id) ?? '') + ev.chunk,
        )
        this.scheduleFlush()
        break
      }
      case 'tool_finished': {
        this.flushPending()
        const tool = this.toolMap.get(ev.tool_call_id)
        if (tool) {
          this.toolMap.set(ev.tool_call_id, {
            ...tool,
            output: ev.content,
            status: ev.is_error ? 'error' : 'done',
          })
          this.invalidateToolCalls()
        }
        this.rawToolOutputs.set(ev.tool_call_id, ev.content)
        this.pendingToolOutput.delete(ev.tool_call_id)
        this.emitLive()
        this.emitTool(ev.tool_call_id)
        break
      }
      case 'message_committed': {
        this.flushPending()
        if (ev.role === 'assistant') {
          // Freeze the turn buffers: the live block stays visible until the
          // committed message renders (ack / next turn), never collapsing the
          // cell before its replacement exists.
          this.lastCommittedAssistantId = ev.message_id
          if (this.hasThinking && !this.thinkingDone) {
            this.thinkingDone = true
            this.emitLive()
          }
        }
        result.onMessageCommitted = true
        break
      }
      case 'context_compacted': {
        result.onMessageCommitted = true
        break
      }
      case 'run_steered': {
        // The steering user message is committed right after; nothing to do.
        break
      }
      case 'message_queued':
      case 'message_dequeued':
      case 'queue_drained': {
        result.onQueueChanged = true
        break
      }
      case 'session_updated': {
        result.sessionUpdated = ev
        break
      }
      case 'session_deleted': {
        result.sessionDeleted = ev
        break
      }
      case 'run_completed':
      case 'run_cancelled': {
        this.flushPending()
        this.isRunning = false
        this.activeRunId = null
        this.runStartedAt = null
        this.error = null
        if (this.hasThinking && !this.thinkingDone) this.thinkingDone = true
        if (ev.type === 'run_completed' && typeof ev.duration_ms === 'number') {
          this.lastCompletion = { runId: ev.run_id, durationMs: ev.duration_ms }
        }
        // Keep thinking/text/toolCalls frozen until clearSettledLive() runs
        // after the settle refetch, so the live cell never collapses early.
        this.emitMeta()
        this.emitLive()
        result.onRunSettled = true
        break
      }
      case 'run_failed': {
        this.flushPending()
        this.resetTurn()
        this.thinkingExpanded = false
        this.expandedTools.clear()
        this.isRunning = false
        this.activeRunId = null
        this.runStartedAt = null
        this.error = ev.error
        this.hasLiveContent = false
        this.emitMeta()
        this.emitLive()
        result.onRunSettled = true
        break
      }
    }
    return result
  }

  // --- internals ------------------------------------------------------------

  private buildMetaSnapshot(): StreamMetaSnapshot {
    return {
      connected: this.connected,
      isRunning: this.isRunning,
      activeRunId: this.activeRunId,
      activeModel: this.activeModel,
      hasLiveContent: this.hasLiveContent,
      error: this.error,
      runStartedAt: this.runStartedAt,
      lastCompletion: this.lastCompletion,
    }
  }

  private buildLiveSnapshot(): StreamLiveSnapshot {
    return {
      isRunning: this.isRunning,
      activeModel: this.activeModel,
      runStartedAt: this.runStartedAt,
      hasThinking: this.hasThinking,
      thinkingDone: this.thinkingDone,
      thinkingChars:
        this.thinkingExpanded || this.thinkingDone ? this.rawThinking.length : 0,
      thinking: this.thinkingExpanded ? this.rawThinking : '',
      thinkingExpanded: this.thinkingExpanded,
      text: this.rawText,
      toolCalls:
        this.toolCallsCache ??
        (this.toolCallsCache = this.toolOrder
          .map((id) => this.toolMap.get(id))
          .filter((tool): tool is LiveToolCall => tool !== undefined)),
    }
  }

  private emitMeta(): void {
    const next = this.buildMetaSnapshot()
    if (metaSnapshotsEqual(this.metaSnapshot, next)) return
    this.metaSnapshot = next
    for (const listener of [...this.metaListeners]) listener()
  }

  private emitLive(): void {
    const next = this.buildLiveSnapshot()
    if (liveSnapshotsEqual(this.liveSnapshot, next)) return
    this.liveSnapshot = next
    for (const listener of [...this.liveListeners]) listener()
  }

  private emitTool(toolId: string): void {
    const listeners = this.toolListeners.get(toolId)
    if (!listeners) return
    for (const listener of [...listeners]) listener()
  }

  private notifyAllTools(): void {
    for (const toolId of [...this.toolListeners.keys()]) this.emitTool(toolId)
  }

  private invalidateToolCalls(): void {
    this.toolCallsCache = null
  }

  private cancelFlushTimer(): void {
    if (this.flushTimer === null) return
    clearTimeout(this.flushTimer)
    this.flushTimer = null
  }

  private totalPendingChars(): number {
    let total = this.pendingThinking.length + this.pendingText.length
    for (const chunk of this.pendingToolOutput.values()) total += chunk.length
    return total
  }

  /** Leading + trailing throttle. Returns true when flushed synchronously. */
  private scheduleFlush(): boolean {
    if (this.totalPendingChars() >= MAX_PENDING_CHARS) {
      this.flushPending()
      return true
    }
    const elapsed = Date.now() - this.lastFlushAt
    if (this.flushTimer === null && elapsed >= this.flushIntervalMs) {
      this.flushPending()
      return true
    }
    if (this.flushTimer === null) {
      const delay = Math.max(1, this.flushIntervalMs - elapsed)
      this.flushTimer = setTimeout(() => {
        this.flushTimer = null
        this.flushPending()
      }, delay)
    }
    return false
  }

  /** Apply every coalesced delta to the raw buffers and notify subscribers. */
  private flushPending(): void {
    this.cancelFlushTimer()
    const thinking = this.pendingThinking
    const text = this.pendingText
    const toolOutput = new Map(this.pendingToolOutput)
    const runId = this.pendingRunId
    this.pendingThinking = ''
    this.pendingText = ''
    this.pendingToolOutput.clear()
    this.pendingRunId = null

    const appliedAny = thinking.length > 0 || text.length > 0 || toolOutput.size > 0
    if (appliedAny) this.lastFlushAt = Date.now()

    let metaChanged = false
    if (runId !== null && (!this.isRunning || runId !== this.activeRunId || !this.hasLiveContent)) {
      this.isRunning = true
      this.activeRunId = runId
      this.hasLiveContent = true
      metaChanged = true
    }

    let liveChanged = false
    if (thinking.length > 0) {
      this.rawThinking += thinking
      liveChanged = true
    }
    if (text.length > 0) {
      this.rawText += text
      liveChanged = true
    }
    for (const [toolId, chunk] of toolOutput) {
      const raw = (this.rawToolOutputs.get(toolId) ?? '') + chunk
      this.rawToolOutputs.set(toolId, raw)
      // Only an expanded tool's snapshot moves; collapsed output stays cached.
      const tool = this.toolMap.get(toolId)
      if (tool && this.expandedTools.has(toolId)) {
        this.toolMap.set(toolId, { ...tool, output: raw })
        this.invalidateToolCalls()
        this.emitTool(toolId)
      }
    }

    if (metaChanged) this.emitMeta()
    if (liveChanged) this.emitLive()
  }

  /**
   * Drop the current turn's content buffers. Expansion flags are preserved:
   * only `run_started` / `run_failed` / `reset` reset those explicitly.
   */
  private resetTurn(): void {
    this.rawThinking = ''
    this.rawText = ''
    this.toolOrder = []
    this.toolMap.clear()
    this.rawToolOutputs.clear()
    this.hasThinking = false
    this.thinkingDone = false
    this.lastCommittedAssistantId = null
    this.pendingThinking = ''
    this.pendingText = ''
    this.pendingToolOutput.clear()
    this.pendingRunId = null
    this.cancelFlushTimer()
    this.invalidateToolCalls()
    this.notifyAllTools()
  }
}

// --- React hooks --------------------------------------------------------------

export interface UseSessionStreamOptions {
  sessionId: string | undefined
  enabled: boolean
  initialAfterSeq: number
  initialActiveRunId: string | null
  /** `started_at` of the active run from the session detail, until `run_started` is seen. */
  initialRunStartedAt?: string | null
  onMessageCommitted?: () => void
  onSessionUpdated?: (ev: Extract<SessionEvent, { type: 'session_updated' }>) => void
  onSessionDeleted?: (ev: Extract<SessionEvent, { type: 'session_deleted' }>) => void
  onRunSettled: () => void
  /** Fired on steer/queue events so clients can refetch the durable queue. */
  onQueueChanged?: () => void
  /**
   * Legacy `useSessionStream` behavior: clear frozen live content immediately
   * on commit/settle instead of waiting for an explicit ack from the screen.
   */
  legacyImmediateClear?: boolean
}

export interface SessionStreamHandle {
  store: SessionStreamStore
  meta: StreamMetaSnapshot
}

export function useStreamMeta(store: SessionStreamStore): StreamMetaSnapshot {
  return useSyncExternalStore(store.subscribeMeta, store.getMetaSnapshot, store.getMetaSnapshot)
}

export function useStreamLive(store: SessionStreamStore): StreamLiveSnapshot {
  return useSyncExternalStore(store.subscribeLive, store.getLiveSnapshot, store.getLiveSnapshot)
}

export function useStreamTool(store: SessionStreamStore, toolId: string): LiveToolCall | undefined {
  const subscribe = useCallback(
    (onStoreChange: () => void) => store.subscribeTool(toolId, onStoreChange),
    [store, toolId],
  )
  const getSnapshot = useCallback(() => store.getToolSnapshot(toolId), [store, toolId])
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot)
}

export function useStreamToolExpanded(store: SessionStreamStore, toolId: string): boolean {
  const subscribe = useCallback(
    (onStoreChange: () => void) => store.subscribeTool(toolId, onStoreChange),
    [store, toolId],
  )
  const getSnapshot = useCallback(() => store.isToolExpanded(toolId), [store, toolId])
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot)
}

/**
 * Own the SSE connection for one session and expose the granular
 * `SessionStreamStore` plus the meta snapshot. The effect only depends on
 * `[sessionId, enabled]`: replay cursors, run ids and callbacks live in refs,
 * so focus refetches never tear the stream down.
 */
export function useSessionStreamStore({
  sessionId,
  enabled,
  initialAfterSeq,
  initialActiveRunId,
  initialRunStartedAt = null,
  onMessageCommitted,
  onSessionUpdated,
  onSessionDeleted,
  onRunSettled,
  onQueueChanged,
  legacyImmediateClear = false,
}: UseSessionStreamOptions): SessionStreamHandle {
  const [store] = useState(() => {
    const created = new SessionStreamStore()
    // Seed synchronously so the very first render already reflects an
    // in-flight run (the SSE effect replays from `initialAfterSeq` after).
    if (initialActiveRunId) created.seedActiveRun(initialActiveRunId, initialRunStartedAt)
    return created
  })

  // Replay cursor / active run live in refs: `["session", id]` refetches must
  // not tear down the connected SSE stream just to re-seed them.
  const initialAfterSeqRef = useRef(initialAfterSeq)
  initialAfterSeqRef.current = initialAfterSeq
  const initialActiveRunIdRef = useRef(initialActiveRunId)
  initialActiveRunIdRef.current = initialActiveRunId
  const initialRunStartedAtRef = useRef(initialRunStartedAt)
  initialRunStartedAtRef.current = initialRunStartedAt

  const onSettledRef = useRef(onRunSettled)
  onSettledRef.current = onRunSettled
  const onMessageCommittedRef = useRef(onMessageCommitted)
  onMessageCommittedRef.current = onMessageCommitted
  const onSessionUpdatedRef = useRef(onSessionUpdated)
  onSessionUpdatedRef.current = onSessionUpdated
  const onSessionDeletedRef = useRef(onSessionDeleted)
  onSessionDeletedRef.current = onSessionDeleted
  const onQueueChangedRef = useRef(onQueueChanged)
  onQueueChangedRef.current = onQueueChanged
  const legacyImmediateClearRef = useRef(legacyImmediateClear)
  legacyImmediateClearRef.current = legacyImmediateClear

  useEffect(() => {
    if (!sessionId || !enabled) {
      store.reset()
      return
    }

    let cancelled = false
    const seedRunId = initialActiveRunIdRef.current
    const prevMeta = store.getMetaSnapshot()
    store.reset({
      activeRunId: seedRunId,
      // The cursor resumes after `run_started` on reconnect, so keep the start
      // time already known for this run instead of resetting the live timer.
      runStartedAt:
        seedRunId && prevMeta.activeRunId === seedRunId && prevMeta.runStartedAt
          ? prevMeta.runStartedAt
          : seedRunId
            ? initialRunStartedAtRef.current
            : null,
      keepLastCompletion: true,
    })

    let cursorSeq = Math.max(initialAfterSeqRef.current, settingsStorage.getSessionLastSeq(sessionId))
    let trackedRunId: string | null = seedRunId
    let retryMs = 500
    let abortController: AbortController | null = null
    let reconnectTimer: ReturnType<typeof setTimeout> | null = null
    let stopRetrying = false
    // Persisting every token event would be a synchronous MMKV write per
    // delta; coalesce to one write per second and flush on unmount.
    let pendingSeq = 0
    let seqTimer: ReturnType<typeof setTimeout> | null = null
    const flushSeq = () => {
      if (seqTimer) {
        clearTimeout(seqTimer)
        seqTimer = null
      }
      if (pendingSeq > 0) {
        settingsStorage.setSessionLastSeq(sessionId, pendingSeq)
        pendingSeq = 0
      }
    }
    const queueSeqPersist = (seq: number) => {
      pendingSeq = seq
      if (seqTimer) return
      seqTimer = setTimeout(flushSeq, 1000)
    }

    const handleEvent = (ev: SessionEvent) => {
      if (ev.seq <= cursorSeq) return
      cursorSeq = ev.seq
      queueSeqPersist(ev.seq)

      if (
        trackedRunId &&
        ev.run_id !== trackedRunId &&
        ev.type !== 'run_started' &&
        ev.type !== 'session_updated' &&
        ev.type !== 'session_deleted'
      ) {
        return
      }

      const applied = store.applyEvent(ev)
      if (ev.type === 'run_started') trackedRunId = ev.run_id
      if (
        ev.type === 'run_completed' ||
        ev.type === 'run_cancelled' ||
        ev.type === 'run_failed'
      ) {
        trackedRunId = null
      }

      if (applied.onMessageCommitted) {
        if (
          legacyImmediateClearRef.current &&
          ev.type === 'message_committed' &&
          ev.role === 'assistant'
        ) {
          // Legacy behavior: drop the frozen turn buffers as soon as the
          // committed assistant message is about to render (refetch below).
          store.ackCommittedMessages(new Set([ev.message_id]))
        }
        onMessageCommittedRef.current?.()
      }
      if (applied.onQueueChanged) onQueueChangedRef.current?.()
      if (applied.sessionUpdated) onSessionUpdatedRef.current?.(applied.sessionUpdated)
      if (applied.sessionDeleted) onSessionDeletedRef.current?.(applied.sessionDeleted)
      if (applied.onRunSettled) {
        if (legacyImmediateClearRef.current) {
          // Legacy behavior: clear live content immediately on settle (Stage 2
          // clears after the refresh finishes instead).
          store.clearSettledLive()
        }
        onSettledRef.current()
      }
    }

    const connect = async () => {
      if (cancelled) return
      abortController?.abort()
      abortController = new AbortController()

      try {
        const baseUrl = normalizeServerUrl(settingsStorage.getServerUrl())
        const token = tokenStorage.getToken()
        const activeProfile = settingsStorage.getProfileSlug()
        const headers: Record<string, string> = {
          Accept: 'text/event-stream',
        }
        if (token) {
          headers['Authorization'] = `Bearer ${token}`
        }
        if (activeProfile) {
          headers['X-Zhermex-Profile'] = activeProfile
        }

        const res = await fetch(
          `${baseUrl}/api/v1/sessions/${encodeURIComponent(sessionId)}/stream?after_seq=${cursorSeq}`,
          {
            method: 'GET',
            headers,
            signal: abortController.signal,
          },
        )

        if (!res.ok || res.body === null) {
          if (res.status === 401) {
            reportUnauthorized()
          }
          // Retrying an auth or missing-session error would spin forever on a dead stream.
          if (res.status === 401 || res.status === 403 || res.status === 404) {
            stopRetrying = true
            store.setConnected(false)
            store.setError(
              res.status === 404
                ? 'Session not found.'
                : 'Session authorization failed. Please sign in again.',
            )
          }
          throw new Error(`Stream HTTP ${res.status}`)
        }

        retryMs = 500
        store.setConnected(true)

        const reader = res.body.getReader()
        const decoder = new TextDecoder()
        let buffer = ''

        while (!cancelled) {
          const { done, value } = await reader.read()
          if (done) break

          buffer += decoder.decode(value, { stream: true })
          const frames = buffer.split('\n\n')
          buffer = frames.pop() ?? ''

          for (const frame of frames) {
            const dataLines: string[] = []
            for (const line of frame.split('\n')) {
              if (line.startsWith('data:')) {
                dataLines.push(line.slice(5).trimStart())
              }
            }
            if (dataLines.length === 0) continue
            try {
              const parsed = JSON.parse(dataLines.join('\n')) as SessionEvent
              handleEvent(parsed)
            } catch {
              // Ignore heartbeat/comment frames
            }
          }
        }
      } catch {
        // Reconnect below unless unmounted
      }

      if (cancelled || stopRetrying) return
      store.setConnected(false)
      reconnectTimer = setTimeout(() => {
        retryMs = Math.min(retryMs * 2, 5000)
        void connect()
      }, retryMs)
    }

    void connect()

    return () => {
      cancelled = true
      if (reconnectTimer) clearTimeout(reconnectTimer)
      abortController?.abort()
      flushSeq()
      store.dispose()
    }
  }, [sessionId, enabled, store])

  const meta = useSyncExternalStore(store.subscribeMeta, store.getMetaSnapshot, store.getMetaSnapshot)
  return { store, meta }
}

/**
 * Backwards-compatible aggregate hook, kept until ChatScreen migrates to the
 * granular subscriptions (Stage 2). Streams thinking as if expanded so the
 * legacy UI keeps rendering it.
 */
export function useSessionStream(options: UseSessionStreamOptions): LiveStreamState {
  const { store, meta } = useSessionStreamStore({ ...options, legacyImmediateClear: true })
  const live = useStreamLive(store)

  // The legacy screen renders streaming thinking text unconditionally; keep
  // the thinking buffer expanded for every run (run_started resets it).
  const activeRunKey = meta.activeRunId ?? ''
  useEffect(() => {
    store.setThinkingExpanded(true)
  }, [store, activeRunKey])

  return {
    connected: meta.connected,
    isRunning: meta.isRunning,
    activeRunId: meta.activeRunId,
    activeModel: meta.activeModel,
    thinking: live.thinking,
    text: live.text,
    toolCalls: live.toolCalls,
    error: meta.error,
    runStartedAt: meta.runStartedAt,
    lastCompletion: meta.lastCompletion,
  }
}
