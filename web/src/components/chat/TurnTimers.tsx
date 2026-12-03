import { TimerIcon } from "@phosphor-icons/react"
import { useEffect, useState } from "react"

import { MessageFooter } from "@/components/ui/message"
import { formatElapsedSince, formatTurnDuration } from "@/lib/duration"

export interface TurnDuration {
  status: "completed" | "cancelled" | "failed"
  durationMs: number
}

/** Discreet final badge rendered under the last assistant message of a finished turn. */
export function TurnDurationFooter({ duration }: { duration: TurnDuration }) {
  const label =
    duration.status === "cancelled"
      ? "Stopped after"
      : duration.status === "failed"
        ? "Failed after"
        : "Took"
  return (
    <MessageFooter className="gap-1 tabular-nums" data-testid="turn-duration">
      <TimerIcon className="size-3.5" />
      <span>
        {label} {formatTurnDuration(duration.durationMs)}
      </span>
    </MessageFooter>
  )
}

/** Live elapsed timer for the active turn, ticking client-side every second. */
export function LiveTurnTimer({ startedAt }: { startedAt: string | null }) {
  const [mountedAt] = useState(() => Date.now())
  const [now, setNow] = useState(() => Date.now())

  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(id)
  }, [])

  const parsed = startedAt ? Date.parse(startedAt) : Number.NaN
  const startMs = Number.isNaN(parsed) ? mountedAt : parsed

  return (
    <MessageFooter className="gap-1 tabular-nums" data-testid="turn-timer">
      <TimerIcon className="size-3.5 animate-pulse" />
      <span aria-live="off">{formatElapsedSince(startMs, now)}</span>
    </MessageFooter>
  )
}
