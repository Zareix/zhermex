import type { MessageRecord, RunRecord } from "../api/types";

/**
 * Formats a turn duration for the chat UI: `0.8s`, `12s`, `1m 05s`, `1h 02m`.
 * Sub-second values keep one decimal so very fast turns don't read as `0s`.
 */
export function formatTurnDuration(ms: number): string {
  const safe = Math.max(0, ms);
  if (safe < 1000) return `${(safe / 1000).toFixed(1)}s`;
  const totalSeconds = Math.floor(safe / 1000);
  if (totalSeconds < 60) return `${totalSeconds}s`;
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  if (hours > 0) return `${hours}h ${String(minutes).padStart(2, "0")}m`;
  return `${minutes}m ${String(seconds).padStart(2, "0")}s`;
}

/** Live elapsed time (whole seconds) since a start instant, clamped against clock skew. */
export function formatElapsedSince(startedAtMs: number, nowMs: number): string {
  const elapsed = Math.max(0, nowMs - startedAtMs);
  return elapsed < 1000 ? "0s" : formatTurnDuration(Math.floor(elapsed / 1000) * 1000);
}

export interface LastCompletion {
  runId: string;
  durationMs: number;
}

/**
 * Maps the last assistant message of each finished turn to its final badge label
 * (`Took 42s` / `Stopped after 12s`). Runs without a known duration, failed runs,
 * and the active run are skipped. The `run_completed` event duration fills the gap
 * until the session detail is refetched.
 */
export function turnDurationLabelsByMessage(
  runs: RunRecord[],
  messages: MessageRecord[],
  activeRunId: string | null,
  lastCompletion: LastCompletion | null,
): Map<string, string> {
  const labels = new Map<string, string>();
  for (const run of runs) {
    if (run.id === activeRunId) continue;
    if (run.status !== "completed" && run.status !== "cancelled" && run.status !== "failed")
      continue;
    const durationMs =
      typeof run.duration_ms === "number"
        ? run.duration_ms
        : lastCompletion?.runId === run.id
          ? lastCompletion.durationMs
          : null;
    if (durationMs === null) continue;
    const prefix =
      run.status === "cancelled"
        ? "Stopped after"
        : run.status === "failed"
          ? "Failed after"
          : "Took";
    labels.set(run.id, `${prefix} ${formatTurnDuration(durationMs)}`);
  }
  if (lastCompletion && lastCompletion.runId !== activeRunId && !labels.has(lastCompletion.runId)) {
    labels.set(lastCompletion.runId, `Took ${formatTurnDuration(lastCompletion.durationMs)}`);
  }

  const lastAssistantByRun = new Map<string, string>();
  for (const msg of messages) {
    if (msg.role === "assistant" && msg.run_id) lastAssistantByRun.set(msg.run_id, msg.id);
  }

  const byMessage = new Map<string, string>();
  for (const [runId, label] of labels) {
    const messageId = lastAssistantByRun.get(runId);
    if (messageId) byMessage.set(messageId, label);
  }
  return byMessage;
}
