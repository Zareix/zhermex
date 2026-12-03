import { useEffect, useRef, useState } from 'react'
import { settingsStorage, tokenStorage } from '../storage'
import { normalizeServerUrl, reportUnauthorized } from './client'
import type { LiveStreamState, SessionEvent } from './types'

const INITIAL_STATE: LiveStreamState = {
  connected: false,
  isRunning: false,
  activeRunId: null,
  activeModel: null,
  thinking: '',
  text: '',
  toolCalls: [],
  error: null,
  runStartedAt: null,
  lastCompletion: null,
}

interface UseSessionStreamOptions {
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
}

export function useSessionStream({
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
}: UseSessionStreamOptions): LiveStreamState {
  const [state, setState] = useState<LiveStreamState>(() => ({
    ...INITIAL_STATE,
    isRunning: Boolean(initialActiveRunId),
    activeRunId: initialActiveRunId,
    runStartedAt: initialActiveRunId ? initialRunStartedAt : null,
  }))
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

  useEffect(() => {
    if (!enabled || !sessionId) {
      setState(INITIAL_STATE)
      return
    }

    let cancelled = false
    const storedSeq = settingsStorage.getSessionLastSeq(sessionId)
    let cursorSeq = Math.max(initialAfterSeq, storedSeq)
    let trackedRunId: string | null = initialActiveRunId
    let retryMs = 500
    let abortController: AbortController | null = null
    let reconnectTimer: ReturnType<typeof setTimeout> | null = null
    let stopRetrying = false
    // Persisting every token event would be a synchronous MMKV write per delta;
    // coalesce to one write per second and flush on unmount.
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

    // The cursor resumes after `run_started` on reconnect, so keep the start time
    // already known for this run instead of resetting the live timer.
    setState((prev) => ({
      ...INITIAL_STATE,
      isRunning: Boolean(initialActiveRunId),
      activeRunId: initialActiveRunId,
      runStartedAt: !initialActiveRunId
        ? null
        : prev.activeRunId === initialActiveRunId && prev.runStartedAt
          ? prev.runStartedAt
          : initialRunStartedAtRef.current,
      lastCompletion: prev.lastCompletion,
    }))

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

      switch (ev.type) {
        case 'run_started':
          trackedRunId = ev.run_id
          setState((prev) => ({
            connected: true,
            isRunning: true,
            activeRunId: ev.run_id,
            activeModel: ev.model,
            thinking: '',
            text: '',
            toolCalls: [],
            error: null,
            runStartedAt: ev.timestamp,
            lastCompletion: prev.lastCompletion,
          }))
          break
        case 'thinking_delta':
          setState((prev) => ({
            ...prev,
            isRunning: true,
            activeRunId: ev.run_id,
            thinking: prev.thinking + ev.delta,
          }))
          break
        case 'text_delta':
          setState((prev) => ({
            ...prev,
            isRunning: true,
            activeRunId: ev.run_id,
            text: prev.text + ev.delta,
          }))
          break
        case 'tool_started':
          setState((prev) => ({
            ...prev,
            isRunning: true,
            activeRunId: ev.run_id,
            toolCalls: [
              ...prev.toolCalls.filter((t) => t.id !== ev.tool_call_id),
              {
                id: ev.tool_call_id,
                name: ev.name,
                arguments: ev.arguments,
                output: '',
                status: 'running',
              },
            ],
          }))
          break
        case 'tool_output':
          setState((prev) => ({
            ...prev,
            toolCalls: prev.toolCalls.map((t) =>
              t.id === ev.tool_call_id ? { ...t, output: t.output + ev.chunk } : t,
            ),
          }))
          break
        case 'tool_finished':
          setState((prev) => ({
            ...prev,
            toolCalls: prev.toolCalls.map((t) =>
              t.id === ev.tool_call_id
                ? {
                    ...t,
                    output: ev.content,
                    status: ev.is_error ? 'error' : 'done',
                  }
                : t,
            ),
          }))
          break
        case 'message_committed':
          setState((prev) => ({
            ...prev,
            thinking: '',
            text: '',
          }))
          onMessageCommittedRef.current?.()
          break
        case 'context_compacted':
          onMessageCommittedRef.current?.()
          break
        case 'run_steered':
          // The steering user message is committed right after; nothing to do.
          break
        case 'message_queued':
        case 'message_dequeued':
        case 'queue_drained':
          onQueueChangedRef.current?.()
          break
        case 'session_updated':
          onSessionUpdatedRef.current?.(ev)
          break
        case 'session_deleted':
          onSessionDeletedRef.current?.(ev)
          break
        case 'run_completed':
        case 'run_cancelled':
          trackedRunId = null
          setState((prev) => ({
            ...prev,
            isRunning: false,
            activeRunId: null,
            thinking: '',
            text: '',
            toolCalls: [],
            error: null,
            runStartedAt: null,
            lastCompletion:
              ev.type === 'run_completed' && typeof ev.duration_ms === 'number'
                ? { runId: ev.run_id, durationMs: ev.duration_ms }
                : prev.lastCompletion,
          }))
          onSettledRef.current()
          break
        case 'run_failed':
          trackedRunId = null
          setState((prev) => ({
            ...prev,
            isRunning: false,
            activeRunId: null,
            thinking: '',
            text: '',
            toolCalls: [],
            error: ev.error,
            runStartedAt: null,
          }))
          onSettledRef.current()
          break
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
            setState((prev) => ({
              ...prev,
              connected: false,
              error:
                res.status === 404
                  ? 'Session not found.'
                  : 'Session authorization failed. Please sign in again.',
            }))
          }
          throw new Error(`Stream HTTP ${res.status}`)
        }

        retryMs = 500
        setState((prev) => ({ ...prev, connected: true }))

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
      setState((prev) => ({ ...prev, connected: false }))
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
    }
  }, [sessionId, enabled, initialAfterSeq, initialActiveRunId])

  return state
}
