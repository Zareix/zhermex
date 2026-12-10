import { afterEach, describe, expect, mock, test } from 'bun:test'
import type {
  LiveToolCall,
  SessionEvent,
  StreamLiveSnapshot,
  StreamMetaSnapshot,
} from '../src/api/types'

// `stream.ts` transitively imports `../storage`, which instantiates native
// Nitro modules (MMKV / Keychain) unavailable under `bun test`. Stub them
// before loading the store: the class under test never touches either.
mock.module('../src/storage', () => ({
  settingsStorage: {
    getSessionLastSeq: () => 0,
    setSessionLastSeq: () => {},
    getServerUrl: () => 'http://localhost:8787',
    getProfileSlug: () => null,
  },
  tokenStorage: {
    getToken: () => null,
  },
}))

const { SessionStreamStore } = await import('../src/api/stream')

type Store = InstanceType<typeof SessionStreamStore>

const SESSION_ID = 'ses_test'
const RUN_ID = 'run_1'
const TIMESTAMP = '2026-01-01T00:00:00.000Z'

type EventOf<T extends SessionEvent['type']> = T extends unknown
  ? Extract<SessionEvent, { type: T }>
  : never
type EventPayload<T extends SessionEvent['type']> = T extends unknown
  ? Omit<
      Extract<SessionEvent, { type: T }>,
      'type' | 'seq' | 'run_id' | 'session_id' | 'timestamp'
    >
  : never

let seqCounter = 0

/** Build a well-formed `SessionEvent` with a monotonic `seq`. */
function ev<T extends SessionEvent['type']>(
  type: T,
  payload: EventPayload<T>,
  runId: string = RUN_ID,
): EventOf<T> {
  return {
    ...payload,
    seq: ++seqCounter,
    run_id: runId,
    session_id: SESSION_ID,
    timestamp: TIMESTAMP,
    type,
  } as EventOf<T>
}

const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms))

// Every store created through `createStore` is disposed after each test so no
// coalescing timer can leak between tests (or after a failing assertion).
const activeStores: Store[] = []

function createStore(options?: { flushIntervalMs?: number }): Store {
  const store = new SessionStreamStore(options)
  activeStores.push(store)
  return store
}

afterEach(() => {
  while (activeStores.length > 0) activeStores.pop()?.dispose()
})

interface ChannelTracker {
  counts: { meta: number; live: number }
  metaSnapshots: StreamMetaSnapshot[]
  liveSnapshots: StreamLiveSnapshot[]
  reset: () => void
}

function trackChannels(store: Store): ChannelTracker {
  const counts = { meta: 0, live: 0 }
  const metaSnapshots: StreamMetaSnapshot[] = []
  const liveSnapshots: StreamLiveSnapshot[] = []

  store.subscribeMeta(() => {
    counts.meta++
    metaSnapshots.push(store.getMetaSnapshot())
  })
  store.subscribeLive(() => {
    counts.live++
    liveSnapshots.push(store.getLiveSnapshot())
  })

  const reset = () => {
    counts.meta = 0
    counts.live = 0
    metaSnapshots.length = 0
    liveSnapshots.length = 0
  }

  return { counts, metaSnapshots, liveSnapshots, reset }
}

interface ToolTracker {
  count: number
  snapshots: Array<LiveToolCall | undefined>
  reset: () => void
}

function trackTool(store: Store, toolId: string): ToolTracker {
  const tracker: ToolTracker = {
    count: 0,
    snapshots: [],
    reset: () => {
      tracker.count = 0
      tracker.snapshots.length = 0
    },
  }
  store.subscribeTool(toolId, () => {
    tracker.count++
    tracker.snapshots.push(store.getToolSnapshot(toolId))
  })
  return tracker
}

function thinkingChunks(count: number, prefix = 'chunk'): string[] {
  return Array.from({ length: count }, (_, index) => `${prefix}-${index};`)
}

describe('SessionStreamStore — collapsed thinking cost', () => {
  test('50 collapsed thinking_delta after the first token produce zero re-renders', () => {
    const store = createStore()
    const channels = trackChannels(store)

    store.applyEvent(ev('run_started', { model: 'model-x' }))
    channels.reset()

    const chunks = thinkingChunks(50)

    // First token is the only one that moves the live snapshot: it flips
    // `hasThinking` (and marks the run as active if it was not already).
    store.applyEvent(ev('thinking_delta', { delta: chunks[0] }))

    expect(channels.counts.live).toBe(1)
    // `run_started` already published this meta state, so the run flags are
    // unchanged here and the meta channel must stay silent.
    expect(channels.counts.meta).toBe(0)

    const live = store.getLiveSnapshot()
    expect(live.hasThinking).toBe(true)
    expect(live.thinking).toBe('')
    expect(live.thinkingChars).toBe(0)
    expect(live.thinkingDone).toBe(false)
    expect(live.thinkingExpanded).toBe(false)

    for (const chunk of chunks.slice(1)) {
      store.applyEvent(ev('thinking_delta', { delta: chunk }))
    }

    // Remaining 49 deltas: 0 notifications on both channels.
    expect(channels.counts.live).toBe(1)
    expect(channels.counts.meta).toBe(0)
    // Same snapshot instance is the proof `useSyncExternalStore` never
    // re-renders: no new immutable object was published.
    expect(store.getLiveSnapshot()).toBe(live)
    // Raw memory still accumulated every chunk.
    expect(store.getThinkingText()).toBe(chunks.join(''))
    expect(store.getThinkingText()).toHaveLength(chunks.join('').length)

    const meta = store.getMetaSnapshot()
    expect(meta.isRunning).toBe(true)
    expect(meta.hasLiveContent).toBe(true)
    expect(meta.activeRunId).toBe(RUN_ID)
  })
})

describe('SessionStreamStore — expanding thinking', () => {
  test('expanding reveals the full accumulated text immediately, then coalesces deltas', async () => {
    const store = createStore({ flushIntervalMs: 30 })
    const channels = trackChannels(store)

    store.applyEvent(ev('run_started', { model: 'model-x' }))
    const chunks = thinkingChunks(50)
    for (const chunk of chunks) store.applyEvent(ev('thinking_delta', { delta: chunk }))

    const full = chunks.join('')
    expect(store.getLiveSnapshot().thinking).toBe('')
    channels.reset()

    store.setThinkingExpanded(true)

    // Expanding publishes the whole collapsed buffer in a single update.
    expect(channels.counts.live).toBe(1)
    expect(channels.counts.meta).toBe(0)
    const expanded = store.getLiveSnapshot()
    expect(expanded.thinkingExpanded).toBe(true)
    expect(expanded.thinking).toBe(full)
    expect(expanded.thinkingChars).toBe(full.length)
    expect(expanded.hasThinking).toBe(true)

    channels.reset()

    // Leading edge: the first delta is flushed synchronously.
    store.applyEvent(ev('thinking_delta', { delta: 'd0' }))
    expect(channels.counts.live).toBe(1)
    expect(store.getLiveSnapshot().thinking).toBe(`${full}d0`)

    // 7 rapid deltas are buffered: no synchronous notification.
    for (let index = 1; index < 8; index++) {
      store.applyEvent(ev('thinking_delta', { delta: `d${index}` }))
    }
    expect(channels.counts.live).toBe(1)
    expect(store.getLiveSnapshot().thinking).toBe(`${full}d0`)

    await sleep(80)

    // Exactly one trailing flush, coalescing everything buffered.
    expect(channels.counts.live).toBe(2)
    expect(store.getLiveSnapshot().thinking).toBe(`${full}d0d1d2d3d4d5d6d7`)
    expect(channels.counts.meta).toBe(0)
  })
})

describe('SessionStreamStore — thinking done transition', () => {
  test('text_delta finalizes collapsed thinking and keeps the text collapsed', () => {
    const store = createStore()
    const channels = trackChannels(store)

    store.applyEvent(ev('run_started', { model: 'model-x' }))
    for (const chunk of thinkingChunks(20)) {
      store.applyEvent(ev('thinking_delta', { delta: chunk }))
    }

    const rawThinking = store.getThinkingText()
    expect(rawThinking.length).toBeGreaterThan(0)
    expect(store.getLiveSnapshot().thinkingDone).toBe(false)
    channels.reset()

    store.applyEvent(ev('text_delta', { delta: 'Hello' }))

    const live = store.getLiveSnapshot()
    expect(live.thinkingDone).toBe(true)
    expect(live.thinkingChars).toBe(rawThinking.length)
    // Still collapsed: the text is not revealed, only its length is.
    expect(live.thinking).toBe('')
    expect(live.thinkingExpanded).toBe(false)
    expect(live.text).toBe('Hello')
    // One update for the whole transition (leading flush of the text delta).
    expect(channels.counts.live).toBe(1)
    expect(channels.counts.meta).toBe(0)
  })
})

describe('SessionStreamStore — text_delta throttling', () => {
  test('leading flush immediately, then a single trailing flush for a rapid burst', async () => {
    const store = createStore({ flushIntervalMs: 30 })
    const channels = trackChannels(store)

    store.applyEvent(ev('run_started', { model: 'model-x' }))
    channels.reset()

    // Leading edge: flushed synchronously, no timer wait.
    store.applyEvent(ev('text_delta', { delta: 'a' }))
    expect(channels.counts.live).toBe(1)
    expect(store.getLiveSnapshot().text).toBe('a')

    // 10 rapid deltas well inside the interval: buffered, invisible.
    for (let index = 0; index < 10; index++) {
      store.applyEvent(ev('text_delta', { delta: `${index}` }))
    }
    expect(channels.counts.live).toBe(1)
    expect(store.getLiveSnapshot().text).toBe('a')

    await sleep(80)

    // A single trailing notification carries the whole coalesced burst.
    expect(channels.counts.live).toBe(2)
    expect(store.getLiveSnapshot().text).toBe('a0123456789')
    // Content deltas never touch the meta channel.
    expect(channels.counts.meta).toBe(0)
  })

  test('huge bursts flush eagerly instead of waiting for the timer', () => {
    const store = createStore({ flushIntervalMs: 10_000 })
    const channels = trackChannels(store)

    store.applyEvent(ev('run_started', { model: 'model-x' }))
    channels.reset()

    const huge = 'x'.repeat(65_000)
    store.applyEvent(ev('text_delta', { delta: huge }))

    // `MAX_PENDING_CHARS` short-circuit: applied without a timer at all.
    expect(channels.counts.live).toBe(1)
    expect(store.getLiveSnapshot().text).toHaveLength(huge.length)
  })
})

describe('SessionStreamStore — collapsed tool output', () => {
  test('collapsed tool_output emits nothing, expansion reveals everything, then coalesces', async () => {
    const store = createStore({ flushIntervalMs: 30 })
    const channels = trackChannels(store)
    const tool = trackTool(store, 'tc_1')

    store.applyEvent(ev('run_started', { model: 'model-x' }))
    store.applyEvent(
      ev('tool_started', {
        tool_call_id: 'tc_1',
        name: 'terminal',
        arguments: { command: 'ls' },
      }),
    )
    channels.reset()
    tool.reset()

    const chunks = thinkingChunks(20, 'out')
    for (const chunk of chunks) {
      store.applyEvent(ev('tool_output', { tool_call_id: 'tc_1', chunk }))
    }

    // Collapsed output is pure raw memory: zero notifications, zero snapshot churn.
    expect(channels.counts.meta).toBe(0)
    expect(channels.counts.live).toBe(0)
    expect(tool.count).toBe(0)
    expect(store.getToolSnapshot('tc_1')?.output).toBe('')
    expect(store.getToolSnapshot('tc_1')?.status).toBe('running')
    expect(store.isToolExpanded('tc_1')).toBe(false)

    store.setToolExpanded('tc_1', true)

    // Expanding notifies the tool channel with the full output, and leaves the
    // meta/live channels untouched (they are not the owner of tool output).
    expect(tool.count).toBe(1)
    expect(tool.snapshots.at(-1)?.output).toBe(chunks.join(''))
    expect(store.getToolSnapshot('tc_1')?.output).toBe(chunks.join(''))
    expect(store.isToolExpanded('tc_1')).toBe(true)
    expect(channels.counts.meta).toBe(0)
    expect(channels.counts.live).toBe(0)

    channels.reset()
    tool.reset()

    // Expanded: leading flush then one coalesced trailing flush, tool channel only.
    for (let index = 0; index < 5; index++) {
      store.applyEvent(ev('tool_output', { tool_call_id: 'tc_1', chunk: `x${index}` }))
    }
    expect(tool.count).toBe(1)
    expect(channels.counts.meta).toBe(0)
    expect(channels.counts.live).toBe(0)

    await sleep(80)

    expect(tool.count).toBe(2)
    expect(channels.counts.meta).toBe(0)
    expect(channels.counts.live).toBe(0)
    expect(store.getToolSnapshot('tc_1')?.output).toBe(`${chunks.join('')}x0x1x2x3x4`)

    channels.reset()
    tool.reset()

    store.applyEvent(
      ev('tool_finished', { tool_call_id: 'tc_1', content: 'final output', is_error: false }),
    )
    expect(store.getToolSnapshot('tc_1')?.status).toBe('done')
    expect(store.getToolSnapshot('tc_1')?.output).toBe('final output')
    expect(tool.count).toBe(1)
    // `tool_finished` also refreshes the live tool list.
    expect(channels.counts.live).toBe(1)

    store.applyEvent(
      ev('tool_finished', { tool_call_id: 'tc_1', content: 'boom', is_error: true }),
    )
    expect(store.getToolSnapshot('tc_1')?.status).toBe('error')
    expect(store.getToolSnapshot('tc_1')?.output).toBe('boom')
  })
})

describe('SessionStreamStore — structural events flush pending deltas', () => {
  test('tool_started flushes the buffered text first and cancels the stale timer', async () => {
    const store = createStore({ flushIntervalMs: 30 })
    const channels = trackChannels(store)

    store.applyEvent(ev('run_started', { model: 'model-x' }))
    channels.reset()

    store.applyEvent(ev('text_delta', { delta: 'leading' }))
    expect(channels.counts.live).toBe(1)

    store.applyEvent(ev('text_delta', { delta: ' trailing' }))
    // Buffered behind the throttle: not visible yet.
    expect(store.getLiveSnapshot().text).toBe('leading')

    store.applyEvent(
      ev('tool_started', {
        tool_call_id: 'tc_9',
        name: 'search',
        arguments: { query: 'x' },
      }),
    )

    // Flushed synchronously *before* the tool structure lands.
    expect(store.getLiveSnapshot().text).toBe('leading trailing')
    expect(store.getLiveSnapshot().toolCalls.map((call) => call.id)).toEqual(['tc_9'])

    const notificationsAfterStructural = channels.counts.live
    await sleep(80)

    // The cancelled timer must not fire later with a stale snapshot.
    expect(channels.counts.live).toBe(notificationsAfterStructural)
    expect(store.getLiveSnapshot().text).toBe('leading trailing')
  })

  test('message_committed flushes buffered deltas first', () => {
    const store = createStore({ flushIntervalMs: 30 })
    const channels = trackChannels(store)

    store.applyEvent(ev('run_started', { model: 'model-x' }))
    store.applyEvent(ev('text_delta', { delta: 'lead' }))
    store.applyEvent(ev('text_delta', { delta: ' buffered' }))
    expect(store.getLiveSnapshot().text).toBe('lead')

    channels.reset()
    const applied = store.applyEvent(
      ev('message_committed', { message_id: 'm-user', role: 'user' }),
    )

    expect(applied.onMessageCommitted).toBe(true)
    expect(store.getLiveSnapshot().text).toBe('lead buffered')
  })

  test('run_completed flushes buffered deltas before settling', async () => {
    const store = createStore({ flushIntervalMs: 30 })
    const channels = trackChannels(store)

    store.applyEvent(ev('run_started', { model: 'model-x' }))
    store.applyEvent(ev('text_delta', { delta: 'lead' }))
    store.applyEvent(ev('text_delta', { delta: ' tail' }))
    expect(store.getLiveSnapshot().text).toBe('lead')

    channels.reset()
    store.applyEvent(ev('run_completed', { usage: null, duration_ms: 10 }))

    expect(store.getLiveSnapshot().text).toBe('lead tail')
    const notificationsAfterSettle = channels.counts.live
    await sleep(80)
    expect(channels.counts.live).toBe(notificationsAfterSettle)
    expect(store.getLiveSnapshot().text).toBe('lead tail')
  })
})

describe('SessionStreamStore — assistant message_committed freeze', () => {
  test('assistant commit freezes the live text until ackCommittedMessages', () => {
    const store = createStore()
    const channels = trackChannels(store)

    store.applyEvent(ev('run_started', { model: 'model-x' }))
    store.applyEvent(ev('thinking_delta', { delta: 'pondering' }))
    store.applyEvent(ev('text_delta', { delta: 'final answer' }))

    const frozen = store.getLiveSnapshot()
    expect(frozen.text).toBe('final answer')
    expect(frozen.hasThinking).toBe(true)
    expect(frozen.thinkingDone).toBe(true)

    const applied = store.applyEvent(
      ev('message_committed', { message_id: 'm1', role: 'assistant' }),
    )
    expect(applied.onMessageCommitted).toBe(true)

    // The cell must never collapse before its replacement message renders.
    expect(store.getLiveSnapshot().text).toBe('final answer')
    expect(store.getLiveSnapshot().hasThinking).toBe(true)
    expect(store.getThinkingText()).toBe('pondering')

    // Only the acked commit clears the frozen turn.
    store.ackCommittedMessages(new Set(['other-message']))
    expect(store.getLiveSnapshot().text).toBe('final answer')

    store.ackCommittedMessages(new Set(['m1']))

    const cleared = store.getLiveSnapshot()
    expect(cleared.text).toBe('')
    expect(cleared.hasThinking).toBe(false)
    expect(cleared.thinkingDone).toBe(false)
    expect(store.getThinkingText()).toBe('')
    expect(channels.counts.live).toBeGreaterThan(0)
  })

  test('a new text_delta before ack clears the old turn and starts fresh', async () => {
    const store = createStore()
    const channels = trackChannels(store)

    store.applyEvent(ev('run_started', { model: 'model-x' }))
    store.applyEvent(ev('thinking_delta', { delta: 'old thinking' }))
    store.applyEvent(ev('text_delta', { delta: 'old answer' }))
    store.applyEvent(ev('message_committed', { message_id: 'm1', role: 'assistant' }))
    expect(store.getLiveSnapshot().text).toBe('old answer')

    channels.reset()

    // No ack: the next delta belongs to a new turn and must not append.
    store.applyEvent(ev('text_delta', { delta: 'fresh answer' }))

    // Old buffers dropped synchronously; the new text is throttled in.
    expect(store.getThinkingText()).toBe('')
    expect(store.getLiveSnapshot().hasThinking).toBe(false)

    await sleep(150)

    const live = store.getLiveSnapshot()
    expect(live.text).toBe('fresh answer')
    expect(live.text).not.toContain('old')
    expect(store.getThinkingText()).toBe('')
    expect(store.getLiveSnapshot().hasThinking).toBe(false)
    expect(channels.counts.meta).toBe(0)

    // The stale commit id was dropped by the fresh turn.
    store.ackCommittedMessages(new Set(['m1']))
    expect(store.getLiveSnapshot().text).toBe('fresh answer')
  })

  test('user / tool message_committed never freeze or clear assistant text', () => {
    for (const role of ['user', 'tool'] as const) {
      const store = createStore()
      store.applyEvent(ev('run_started', { model: 'model-x' }))
      store.applyEvent(ev('text_delta', { delta: 'assistant draft' }))
      expect(store.getLiveSnapshot().text).toBe('assistant draft')

      const applied = store.applyEvent(
        ev('message_committed', { message_id: `m-${role}`, role }),
      )
      expect(applied.onMessageCommitted).toBe(true)
      expect(store.getLiveSnapshot().text).toBe('assistant draft')

      // Nothing was frozen, so an ack is a no-op.
      store.ackCommittedMessages(new Set([`m-${role}`]))
      expect(store.getLiveSnapshot().text).toBe('assistant draft')
    }
  })
})

describe('SessionStreamStore — run settlement', () => {
  test('run_completed keeps live content frozen until clearSettledLive', () => {
    const store = createStore()
    const channels = trackChannels(store)

    store.applyEvent(ev('run_started', { model: 'model-x' }))
    store.applyEvent(ev('thinking_delta', { delta: 'hmm' }))
    store.applyEvent(ev('text_delta', { delta: 'done text' }))
    store.applyEvent(
      ev('tool_started', {
        tool_call_id: 'tc_1',
        name: 'terminal',
        arguments: { command: 'ls' },
      }),
    )

    channels.reset()
    const applied = store.applyEvent(ev('run_completed', { usage: null, duration_ms: 1234 }))

    expect(applied.onRunSettled).toBe(true)
    const meta = store.getMetaSnapshot()
    expect(meta.isRunning).toBe(false)
    expect(meta.activeRunId).toBeNull()
    expect(meta.runStartedAt).toBeNull()
    expect(meta.lastCompletion).toEqual({ runId: RUN_ID, durationMs: 1234 })
    // Content stays visible until the settle refetch lands.
    expect(meta.hasLiveContent).toBe(true)
    expect(channels.counts.meta).toBeGreaterThan(0)

    const frozen = store.getLiveSnapshot()
    expect(frozen.text).toBe('done text')
    expect(frozen.hasThinking).toBe(true)
    expect(frozen.thinkingDone).toBe(true)
    expect(frozen.toolCalls.map((call) => call.id)).toEqual(['tc_1'])

    channels.reset()
    store.clearSettledLive()

    const clearedMeta = store.getMetaSnapshot()
    expect(clearedMeta.hasLiveContent).toBe(false)
    expect(clearedMeta.lastCompletion).toEqual({ runId: RUN_ID, durationMs: 1234 })

    const cleared = store.getLiveSnapshot()
    expect(cleared.text).toBe('')
    expect(cleared.thinking).toBe('')
    expect(cleared.hasThinking).toBe(false)
    expect(cleared.toolCalls).toEqual([])
    expect(store.getThinkingText()).toBe('')
    expect(channels.counts.live).toBeGreaterThan(0)
  })

  test('run_cancelled settles without recording a completion duration', () => {
    const store = createStore()

    store.applyEvent(ev('run_started', { model: 'model-x' }))
    store.applyEvent(ev('text_delta', { delta: 'partial' }))

    const applied = store.applyEvent(ev('run_cancelled', {}))

    expect(applied.onRunSettled).toBe(true)
    const meta = store.getMetaSnapshot()
    expect(meta.isRunning).toBe(false)
    expect(meta.lastCompletion).toBeNull()
    expect(meta.hasLiveContent).toBe(true)
    // Cancelled runs keep their content frozen like completed ones.
    expect(store.getLiveSnapshot().text).toBe('partial')
  })

  test('run_failed settles and clears live content immediately', () => {
    const store = createStore()
    const channels = trackChannels(store)

    store.applyEvent(ev('run_started', { model: 'model-x' }))
    store.applyEvent(ev('thinking_delta', { delta: 'hmm' }))
    store.applyEvent(ev('text_delta', { delta: 'partial answer' }))
    expect(store.getLiveSnapshot().text).toBe('partial answer')

    channels.reset()
    const applied = store.applyEvent(ev('run_failed', { error: 'provider exploded' }))

    expect(applied.onRunSettled).toBe(true)
    const meta = store.getMetaSnapshot()
    expect(meta.isRunning).toBe(false)
    expect(meta.activeRunId).toBeNull()
    expect(meta.error).toBe('provider exploded')
    expect(meta.hasLiveContent).toBe(false)

    const live = store.getLiveSnapshot()
    expect(live.text).toBe('')
    expect(live.thinking).toBe('')
    expect(live.hasThinking).toBe(false)
    expect(live.toolCalls).toEqual([])
    expect(store.getThinkingText()).toBe('')
    // No completion duration is recorded for a failure.
    expect(meta.lastCompletion).toBeNull()
    expect(channels.counts.meta).toBeGreaterThan(0)
  })
})
