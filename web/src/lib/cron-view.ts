import type { ContentPart, MessageRecord, SessionRecord } from "@/lib/api"

export type CronViewMode = "simplified" | "thread"

const CRON_TITLE_PREFIX_RE = /^\[cron\]\s*/i

/** True when a session was spawned by a scheduled cron job. */
export function isCronSession(
  session: Pick<SessionRecord, "source" | "cron_id"> | null | undefined,
): boolean {
  if (!session) return false
  return session.source === "cron" || Boolean(session.cron_id)
}

/** Strips the leading `[Cron] ` prefix added by CronEngine for cleaner display. */
export function cleanCronTitle(title: string | null | undefined): string {
  const raw = title?.trim() ?? ""
  if (!raw) return "Cron result"
  const stripped = raw.replace(CRON_TITLE_PREFIX_RE, "").trim()
  return stripped || raw
}

/**
 * Cron sessions default to the simplified reader view until the user sends a
 * follow-up message (> 1 user message in the session).
 */
export function defaultCronViewMode(
  session: Pick<SessionRecord, "source" | "cron_id"> | null | undefined,
  messages: readonly Pick<MessageRecord, "role">[],
): CronViewMode {
  if (!isCronSession(session)) return "thread"
  let userCount = 0
  for (const msg of messages) {
    if (msg.role === "user") {
      userCount += 1
      if (userCount > 1) return "thread"
    }
  }
  return "simplified"
}

function hasRenderableAssistantOutput(parts: readonly ContentPart[]): boolean {
  for (const part of parts) {
    if (part.type === "text" && part.text.trim().length > 0) return true
    if (part.type === "attachment" || part.type === "image_url" || part.type === "embed_url") {
      return true
    }
  }
  return false
}

/**
 * Picks the last assistant message that carries visible output (text, images,
 * HTML embeds, or file attachments), ignoring thinking-only or tool-call-only turns.
 */
export function selectCronOutputMessage(messages: readonly MessageRecord[]): MessageRecord | null {
  for (let i = messages.length - 1; i >= 0; i--) {
    const msg = messages[i]
    if (msg.role === "assistant" && hasRenderableAssistantOutput(msg.parts)) {
      return msg
    }
  }
  return null
}

/** Formats an ISO timestamp into a compact readable date/time string. */
export function formatCronTimestamp(iso: string | null | undefined): string | null {
  if (!iso) return null
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return null
  return new Intl.DateTimeFormat(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  }).format(date)
}
