import { TimerIcon } from "@phosphor-icons/react"
import { useEffect, useState } from "react"

import { ProfileBotAvatar } from "@/components/ProfileBotAvatar"
import { MessageFooter } from "@/components/ui/message"
import { formatElapsedSince, formatTurnDuration } from "@/lib/duration"
import { type ProfileRecord } from "@/lib/api"

export interface TurnDuration {
  status: "completed" | "cancelled" | "failed"
  durationMs: number
}

/** Discreet final badge rendered under the last assistant message of a finished turn. */
export function TurnDurationFooter({
  duration,
  profile,
  paused = true,
}: {
  duration: TurnDuration
  profile?: Pick<ProfileRecord, "slug" | "avatar">
  /** Old replies stay frozen; only the last one breathes. */
  paused?: boolean
}) {
  const label =
    duration.status === "cancelled"
      ? "Stopped after"
      : duration.status === "failed"
        ? "Failed after"
        : "Took"
  return (
    <>
      {profile ? (
        <ProfileBotAvatar
          profile={profile}
          size={14}
          paused={paused}
          state="default"
          title={`Profil ${profile.slug}`}
        />
      ) : (
        <TimerIcon className="size-3.5" />
      )}
      <span data-testid="turn-duration">
        {label} {formatTurnDuration(duration.durationMs)}
      </span>
    </>
  )
}

/** Live elapsed timer for the active turn, ticking client-side every second. */
export function LiveTurnTimer({
  startedAt,
  profile,
}: {
  startedAt: string | null
  profile?: Pick<ProfileRecord, "slug" | "avatar">
}) {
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
      {profile ? (
        <ProfileBotAvatar profile={profile} size={14} state="working" title="En cours" />
      ) : (
        <TimerIcon className="size-3.5 animate-pulse" />
      )}
      <span aria-live="off">{formatElapsedSince(startMs, now)}</span>
    </MessageFooter>
  )
}
