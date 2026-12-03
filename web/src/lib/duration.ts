/**
 * Formats a turn duration for the chat UI: `0.8s`, `12s`, `1m 05s`, `1h 02m`.
 * Sub-second values keep one decimal so very fast turns don't read as `0s`.
 */
export function formatTurnDuration(ms: number): string {
  const safe = Math.max(0, ms)
  if (safe < 1000) return `${(safe / 1000).toFixed(1)}s`
  const totalSeconds = Math.floor(safe / 1000)
  if (totalSeconds < 60) return `${totalSeconds}s`
  const hours = Math.floor(totalSeconds / 3600)
  const minutes = Math.floor((totalSeconds % 3600) / 60)
  const seconds = totalSeconds % 60
  if (hours > 0) return `${hours}h ${String(minutes).padStart(2, "0")}m`
  return `${minutes}m ${String(seconds).padStart(2, "0")}s`
}

/** Live elapsed time (whole seconds) since a start instant, clamped against clock skew. */
export function formatElapsedSince(startedAtMs: number, nowMs: number): string {
  const elapsed = Math.max(0, nowMs - startedAtMs)
  return elapsed < 1000 ? "0s" : formatTurnDuration(Math.floor(elapsed / 1000) * 1000)
}
