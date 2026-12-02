import { useEffect, useRef, useState } from "react";
import type { SessionEvent } from "@/lib/api";

export interface LiveStreamState {
  connected: boolean;
  isRunning: boolean;
  activeRunId: string | null;
  activeModel: string | null;
  thinking: string;
  text: string;
  error: string | null;
}

const INITIAL_STATE: LiveStreamState = {
  connected: false,
  isRunning: false,
  activeRunId: null,
  activeModel: null,
  thinking: "",
  text: "",
  error: null,
};

interface UseSessionStreamOptions {
  sessionId: string;
  enabled: boolean;
  /** Starting sequence cursor; pass 0 when catching up on an already-active run, or latestSeq when idle. */
  initialAfterSeq: number;
  /** If reconnecting mid-run, only replay deltas belonging to this run_id (or newer runs). */
  initialActiveRunId: string | null;
  onRunSettled: () => void;
}

export function useSessionStream({
  sessionId,
  enabled,
  initialAfterSeq,
  initialActiveRunId,
  onRunSettled,
}: UseSessionStreamOptions): LiveStreamState {
  const [state, setState] = useState<LiveStreamState>(() => ({
    ...INITIAL_STATE,
    isRunning: Boolean(initialActiveRunId),
    activeRunId: initialActiveRunId,
  }));

  const onSettledRef = useRef(onRunSettled);
  onSettledRef.current = onRunSettled;

  useEffect(() => {
    if (!enabled) return;

    let cancelled = false;
    let cursorSeq = initialAfterSeq;
    let trackedRunId: string | null = initialActiveRunId;
    let retryMs = 500;
    let abortController: AbortController | null = null;
    let reconnectTimer: ReturnType<typeof setTimeout> | null = null;

    setState({
      ...INITIAL_STATE,
      isRunning: Boolean(initialActiveRunId),
      activeRunId: initialActiveRunId,
    });

    const handleEvent = (ev: SessionEvent) => {
      if (ev.seq <= cursorSeq) return;
      cursorSeq = ev.seq;

      // When replaying from seq=0 to catch up on a mid-run reconnect, skip events from older runs
      if (trackedRunId && ev.run_id !== trackedRunId && ev.type !== "run_started") {
        return;
      }

      switch (ev.type) {
        case "run_started":
          trackedRunId = ev.run_id;
          setState({
            connected: true,
            isRunning: true,
            activeRunId: ev.run_id,
            activeModel: ev.model,
            thinking: "",
            text: "",
            error: null,
          });
          break;
        case "thinking_delta":
          setState((prev) => ({
            ...prev,
            isRunning: true,
            activeRunId: ev.run_id,
            thinking: prev.thinking + ev.delta,
          }));
          break;
        case "text_delta":
          setState((prev) => ({
            ...prev,
            isRunning: true,
            activeRunId: ev.run_id,
            text: prev.text + ev.delta,
          }));
          break;
        case "run_completed":
        case "run_cancelled":
          trackedRunId = null;
          setState((prev) => ({
            ...prev,
            isRunning: false,
            activeRunId: null,
            thinking: "",
            text: "",
            error: null,
          }));
          onSettledRef.current();
          break;
        case "run_failed":
          trackedRunId = null;
          setState((prev) => ({
            ...prev,
            isRunning: false,
            activeRunId: null,
            thinking: "",
            text: "",
            error: ev.error,
          }));
          onSettledRef.current();
          break;
        default:
          break;
      }
    };

    const connect = async () => {
      if (cancelled) return;
      abortController?.abort();
      abortController = new AbortController();

      try {
        const res = await fetch(
          `/api/v1/sessions/${encodeURIComponent(sessionId)}/stream?after_seq=${cursorSeq}`,
          {
            credentials: "include",
            headers: { Accept: "text/event-stream" },
            signal: abortController.signal,
          },
        );

        if (!res.ok || !res.body) {
          throw new Error(`Stream HTTP ${res.status}`);
        }

        retryMs = 500;
        setState((prev) => ({ ...prev, connected: true }));

        const reader = res.body.getReader();
        const decoder = new TextDecoder();
        let buffer = "";

        while (!cancelled) {
          const { done, value } = await reader.read();
          if (done) break;

          buffer += decoder.decode(value, { stream: true });
          const frames = buffer.split("\n\n");
          buffer = frames.pop() ?? "";

          for (const frame of frames) {
            const dataLines: string[] = [];
            for (const line of frame.split("\n")) {
              if (line.startsWith("data:")) {
                dataLines.push(line.slice(5).trimStart());
              }
            }
            if (dataLines.length === 0) continue;
            try {
              const parsed = JSON.parse(dataLines.join("\n")) as SessionEvent;
              handleEvent(parsed);
            } catch {
              // Ignore heartbeat/comment frames
            }
          }
        }
      } catch {
        // Reconnect below unless unmounted
      }

      if (cancelled) return;
      setState((prev) => ({ ...prev, connected: false }));
      reconnectTimer = setTimeout(() => {
        retryMs = Math.min(retryMs * 2, 5000);
        void connect();
      }, retryMs);
    };

    const triggerImmediateReconnect = () => {
      if (cancelled || document.visibilityState === "hidden") return;
      if (reconnectTimer) {
        clearTimeout(reconnectTimer);
        reconnectTimer = null;
        retryMs = 500;
        void connect();
      }
    };

    window.addEventListener("online", triggerImmediateReconnect);
    document.addEventListener("visibilitychange", triggerImmediateReconnect);

    void connect();

    return () => {
      cancelled = true;
      if (reconnectTimer) clearTimeout(reconnectTimer);
      abortController?.abort();
      window.removeEventListener("online", triggerImmediateReconnect);
      document.removeEventListener("visibilitychange", triggerImmediateReconnect);
    };
  }, [sessionId, enabled, initialAfterSeq, initialActiveRunId]);

  return state;
}
