import { useMutation, useQueryClient } from "@tanstack/react-query"

import { ApiClientError, type QueuedMessageRecord, api } from "@/lib/api"

const apiErrorMessage = (err: unknown, fallback: string) =>
  err instanceof ApiClientError ? err.message : fallback

/** Plain text preview of a queued message's first text part. */
function queuedText(q: QueuedMessageRecord): string {
  return (
    q.parts
      .filter((p) => p.type === "text")
      .map((p) => p.text)
      .join(" ")
      .trim() || "(attachment)"
  )
}

/** Durable queue chips (issue #17), rendered between the message list and the composer. */
export function QueuedMessages({
  sessionId,
  queuedMessages,
  isRunning,
  onError,
  onDrained,
}: {
  sessionId: string
  queuedMessages: QueuedMessageRecord[]
  isRunning: boolean
  onError: (msg: string) => void
  onDrained: () => void
}) {
  const queryClient = useQueryClient()

  const removeQueuedMutation = useMutation({
    mutationFn: (messageId: string) => api.deleteQueuedMessage(sessionId, messageId),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ["session-queue", sessionId] }),
    onError: (err) => onError(apiErrorMessage(err, "Failed to remove message")),
  })

  const reorderQueuedMutation = useMutation({
    mutationFn: ({ messageId, position }: { messageId: string; position: number }) =>
      api.reorderQueuedMessage(sessionId, messageId, position),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ["session-queue", sessionId] }),
    onError: (err) => onError(apiErrorMessage(err, "Failed to reorder message")),
  })

  const drainQueueMutation = useMutation({
    mutationFn: () => api.drainSessionQueue(sessionId),
    onSuccess: () => {
      onDrained()
      queryClient.invalidateQueries({ queryKey: ["session-queue", sessionId] })
      queryClient.invalidateQueries({ queryKey: ["session", sessionId] })
    },
    onError: (err) => onError(apiErrorMessage(err, "Failed to send queued messages")),
  })

  if (queuedMessages.length === 0) return null

  return (
    <div className="shrink-0 px-4 pt-2 md:px-6">
      <div className="mx-auto flex w-full max-w-3xl flex-wrap items-center gap-1.5">
        {queuedMessages.map((q, idx) => (
          <div
            key={q.id}
            className="flex items-center gap-1 rounded-full bg-muted py-1 pr-1 pl-2.5 text-xs"
          >
            <span className="max-w-48 truncate">{queuedText(q)}</span>
            <button
              type="button"
              className="rounded-full px-1 hover:bg-background/60 disabled:opacity-30"
              aria-label="Move up"
              disabled={idx === 0}
              onClick={() => reorderQueuedMutation.mutate({ messageId: q.id, position: idx - 1 })}
            >
              ↑
            </button>
            <button
              type="button"
              className="rounded-full px-1 hover:bg-background/60 disabled:opacity-30"
              aria-label="Move down"
              disabled={idx === queuedMessages.length - 1}
              onClick={() => reorderQueuedMutation.mutate({ messageId: q.id, position: idx + 1 })}
            >
              ↓
            </button>
            <button
              type="button"
              className="rounded-full px-1 hover:bg-background/60"
              aria-label="Remove queued message"
              onClick={() => removeQueuedMutation.mutate(q.id)}
            >
              ×
            </button>
          </div>
        ))}
        {!isRunning && (
          <button
            type="button"
            className="rounded-full bg-primary/15 px-2.5 py-1 text-xs font-medium text-primary hover:bg-primary/25"
            onClick={() => drainQueueMutation.mutate()}
            disabled={drainQueueMutation.isPending}
          >
            Send queued ({queuedMessages.length})
          </button>
        )}
      </div>
    </div>
  )
}
