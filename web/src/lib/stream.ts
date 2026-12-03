import { useEffect, useRef, useState } from "react"

import { getActiveProfileSlug, type SessionEvent } from "@/lib/api"

export interface LiveToolCall {
  id: string
  name: string
  arguments: unknown
  output: string
  status: "running" | "done" | "error"
}

export interface LiveStreamState {
  isRunning: boolean
  activeRunId: string | null
  thinking: string
  text: string
  toolCalls: LiveToolCall[]
  error: string | null
  /** ISO timestamp of the active run's `run_started` event (drives the live timer). */
  runStartedAt: string | null
  /** Authoritative duration from the last `run_completed` seen on this stream. */
  lastCompletion: { runId: string; durationMs: number } | null
  /** message_id of the last `message_committed`: turn buffers freeze until that message renders. */
  lastCommittedId: string | null
}

const INITIAL_STATE: LiveStreamState = {
  isRunning: false,
  activeRunId: null,
  thinking: "",
  text: "",
  toolCalls: [],
  error: null,
  runStartedAt: null,
  lastCompletion: null,
  lastCommittedId: null,
}

// Turn events reset the buffers only once the previous turn's committed message
// has actually rendered (SessionChatView swaps the live block on that refetch),
// never at commit time — resetting early collapses the live block before its
// committed replacement exists, which makes the whole conversation scroll up.
function nextTurnState(prev: LiveStreamState, patch: Partial<LiveStreamState>): LiveStreamState {
  const fresh = prev.lastCommittedId !== null
  return {
    ...prev,
    ...(fresh && { thinking: "", text: "", toolCalls: [] }),
    lastCommittedId: null,
    ...patch,
  }
}

interface UseSessionStreamOptions {
  sessionId: string
  enabled: boolean
  initialAfterSeq: number
  initialActiveRunId: string | null
  /** `started_at` of the active run from the session detail, until `run_started` replays. */
  initialRunStartedAt?: string | null
  onMessageCommitted?: () => void
  onSessionUpdated?: (ev: Extract<SessionEvent, { type: "session_updated" }>) => void
  onSessionDeleted?: (ev: Extract<SessionEvent, { type: "session_deleted" }>) => void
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
    if (!enabled) return

    let cancelled = false
    let cursorSeq = initialAfterSeq
    let trackedRunId: string | null = initialActiveRunId
    let retryMs = 500
    let abortController: AbortController | null = null
    let reconnectTimer: ReturnType<typeof setTimeout> | null = null

    setState({
      ...INITIAL_STATE,
      isRunning: Boolean(initialActiveRunId),
      activeRunId: initialActiveRunId,
      runStartedAt: initialActiveRunId ? initialRunStartedAtRef.current : null,
    })

    const handleEvent = (ev: SessionEvent) => {
      if (ev.seq <= cursorSeq) return
      cursorSeq = ev.seq

      if (
        trackedRunId &&
        ev.run_id !== trackedRunId &&
        ev.type !== "run_started" &&
        ev.type !== "session_updated" &&
        ev.type !== "session_deleted"
      ) {
        return
      }

      switch (ev.type) {
        case "run_started":
          trackedRunId = ev.run_id
          setState((prev) => ({
            isRunning: true,
            activeRunId: ev.run_id,
            thinking: "",
            text: "",
            toolCalls: [],
            error: null,
            runStartedAt: ev.timestamp,
            lastCompletion: prev.lastCompletion,
            lastCommittedId: null,
          }))
          break
        case "thinking_delta":
          setState((prev) =>
            nextTurnState(prev, {
              isRunning: true,
              activeRunId: ev.run_id,
              thinking: (prev.lastCommittedId === null ? prev.thinking : "") + ev.delta,
            }),
          )
          break
        case "text_delta":
          setState((prev) =>
            nextTurnState(prev, {
              isRunning: true,
              activeRunId: ev.run_id,
              text: (prev.lastCommittedId === null ? prev.text : "") + ev.delta,
            }),
          )
          break
        case "tool_started":
          setState((prev) =>
            nextTurnState(prev, {
              isRunning: true,
              activeRunId: ev.run_id,
              toolCalls: [
                ...(prev.lastCommittedId === null
                  ? prev.toolCalls.filter((t) => t.id !== ev.tool_call_id)
                  : []),
                {
                  id: ev.tool_call_id,
                  name: ev.name,
                  arguments: ev.arguments,
                  output: "",
                  status: "running" as const,
                },
              ],
            }),
          )
          break
        case "tool_output":
          setState((prev) => ({
            ...prev,
            toolCalls: prev.toolCalls.map((t) =>
              t.id === ev.tool_call_id ? { ...t, output: t.output + ev.chunk } : t,
            ),
          }))
          break
        case "tool_finished":
          setState((prev) => ({
            ...prev,
            toolCalls: prev.toolCalls.map((t) =>
              t.id === ev.tool_call_id
                ? {
                    ...t,
                    output: ev.content,
                    status: ev.is_error ? "error" : "done",
                  }
                : t,
            ),
          }))
          break
        case "message_committed":
          // Freeze the turn buffers: the live block stays visible until the
          // committed message renders (refetch), then swaps in the same commit.
          setState((prev) => ({ ...prev, lastCommittedId: ev.message_id }))
          onMessageCommittedRef.current?.()
          break
        case "context_compacted":
          onMessageCommittedRef.current?.()
          break
        case "run_steered":
          // The steering user message is committed right after; nothing to do.
          break
        case "message_queued":
        case "message_dequeued":
        case "queue_drained":
          onQueueChangedRef.current?.()
          break
        case "session_updated":
          onSessionUpdatedRef.current?.(ev)
          break
        case "session_deleted":
          onSessionDeletedRef.current?.(ev)
          break
        case "run_completed":
        case "run_cancelled":
          trackedRunId = null
          setState((prev) => ({
            ...prev,
            isRunning: false,
            activeRunId: null,
            error: null,
            runStartedAt: null,
            lastCompletion:
              ev.type === "run_completed" && typeof ev.duration_ms === "number"
                ? { runId: ev.run_id, durationMs: ev.duration_ms }
                : prev.lastCompletion,
            // Keep thinking/text/toolCalls/lastCommittedId frozen: the settle
            // refetch hides the live block in the same commit that renders the
            // committed message. Clearing here collapses the block while it is
            // still mounted (stale active_run), which scrolls the thread up.
          }))
          onSettledRef.current()
          break
        case "run_failed":
          trackedRunId = null
          setState((prev) => ({
            ...prev,
            isRunning: false,
            activeRunId: null,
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
        const activeProfile = getActiveProfileSlug()
        const res = await fetch(
          `/api/v1/sessions/${encodeURIComponent(sessionId)}/stream?after_seq=${cursorSeq}`,
          {
            credentials: "include",
            headers: {
              Accept: "text/event-stream",
              ...(activeProfile ? { "X-Zhermex-Profile": activeProfile } : {}),
            },
            signal: abortController.signal,
          },
        )

        if (!res.ok || !res.body) {
          throw new Error(`Stream HTTP ${res.status}`)
        }

        retryMs = 500

        const reader = res.body.getReader()
        const decoder = new TextDecoder()
        let buffer = ""

        // oxlint-disable-next-line typescript/no-unnecessary-condition -- set by the cleanup closure
        while (!cancelled) {
          const { done, value } = await reader.read()
          if (done) break

          buffer += decoder.decode(value, { stream: true })
          const frames = buffer.split("\n\n")
          buffer = frames.pop() ?? ""

          for (const frame of frames) {
            const dataLines: string[] = []
            for (const line of frame.split("\n")) {
              if (line.startsWith("data:")) {
                dataLines.push(line.slice(5).trimStart())
              }
            }
            if (dataLines.length === 0) continue
            try {
              const parsed = JSON.parse(dataLines.join("\n")) as SessionEvent
              handleEvent(parsed)
            } catch {
              // Ignore heartbeat/comment frames
            }
          }
        }
      } catch {
        // Reconnect below unless unmounted
      }

      // oxlint-disable-next-line typescript/no-unnecessary-condition -- set by the cleanup closure
      if (cancelled) return
      reconnectTimer = setTimeout(() => {
        retryMs = Math.min(retryMs * 2, 5000)
        void connect()
      }, retryMs)
    }

    const triggerImmediateReconnect = () => {
      if (cancelled || document.visibilityState === "hidden") return
      if (reconnectTimer) {
        clearTimeout(reconnectTimer)
        reconnectTimer = null
        retryMs = 500
        void connect()
      }
    }

    window.addEventListener("online", triggerImmediateReconnect)
    document.addEventListener("visibilitychange", triggerImmediateReconnect)

    void connect()

    return () => {
      cancelled = true
      if (reconnectTimer) clearTimeout(reconnectTimer)
      abortController?.abort()
      window.removeEventListener("online", triggerImmediateReconnect)
      document.removeEventListener("visibilitychange", triggerImmediateReconnect)
    }
  }, [sessionId, enabled, initialAfterSeq, initialActiveRunId])

  return state
}
