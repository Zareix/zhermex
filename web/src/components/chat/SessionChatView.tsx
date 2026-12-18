import {
  ArticleIcon,
  ArrowClockwiseIcon,
  ChatTextIcon,
  ClockIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import { useEffect, useMemo, useRef, useState, useCallback } from "react"
import { ThinkingOrb } from "thinking-orbs"

import { CompactionCheckpoint } from "@/components/chat/CompactionCheckpoint"
import { CronResultView } from "@/components/chat/CronResultView"
import { MessageRow } from "@/components/chat/MessageRow"
import { PromptComposer } from "@/components/chat/PromptComposer"
import { QueuedMessages } from "@/components/chat/QueuedMessages"
import { ReasoningTrace } from "@/components/chat/ReasoningTrace"
import { SecretPromptBar } from "@/components/chat/SecretPromptCard"
import { SessionInfoButton } from "@/components/chat/SessionInfoButton"
import { ToolCallGroupTrace, type ResolvedToolGroupStep } from "@/components/chat/ToolCallTrace"
import { type TurnDuration, LiveTurnTimer, TurnDurationFooter } from "@/components/chat/TurnTimers"
import { useDraftAttachments } from "@/components/chat/useDraftAttachments"
import { UserMessageRail } from "@/components/chat/UserMessageRail"
import { MarkdownMessage } from "@/components/MarkdownMessage"
import { useProviderModels } from "@/components/ModelSelector"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Bubble, BubbleContent } from "@/components/ui/bubble"
import { Button } from "@/components/ui/button"
import { Empty, EmptyDescription } from "@/components/ui/empty"
import { Message, MessageContent, MessageFooter } from "@/components/ui/message"
import {
  MessageScroller,
  MessageScrollerButton,
  MessageScrollerContent,
  MessageScrollerItem,
  MessageScrollerProvider,
  MessageScrollerViewport,
  useMessageScroller,
} from "@/components/ui/message-scroller"
import { Skeleton } from "@/components/ui/skeleton"
import { Trace, TraceIcon, TraceLine, TraceTitle } from "@/components/ui/trace"
import { ApiClientError, type ContentPart, type SessionCompactionRecord, api } from "@/lib/api"
import {
  type CronViewMode,
  cleanCronTitle,
  defaultCronViewMode,
  isCronSession,
  selectCronOutputMessage,
} from "@/lib/cron-view"
import { type LiveToolCall, useSessionStream } from "@/lib/stream"
import { buildChatTimeline } from "@/lib/tool-groups"
import { useProfiles } from "@/lib/useProfiles"

function SessionChatInner({ sessionId }: { sessionId: string }) {
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const { scrollToEnd } = useMessageScroller()
  const [draft, setDraft] = useState("")
  const [sendError, setSendError] = useState<string | null>(null)
  const [steering, setSteering] = useState(false)
  const [cronViewOverride, setCronViewOverride] = useState<CronViewMode | null>(null)
  const [resolvedSecretIds, setResolvedSecretIds] = useState<Set<string>>(() => new Set())

  const detailQuery = useQuery({
    queryKey: ["session", sessionId],
    queryFn: () => api.getSession(sessionId),
  })

  const queueQuery = useQuery({
    queryKey: ["session-queue", sessionId],
    queryFn: () => api.getSessionQueue(sessionId),
  })

  const configQuery = useQuery({
    queryKey: ["config"],
    queryFn: api.getConfig,
    staleTime: 60_000,
  })

  const defaultProvider = configQuery.data?.profile.model.provider ?? ""
  const defaultModel = configQuery.data?.profile.model.name ?? ""

  // Vision capability of the effective session model (override or default).
  const effectiveModel = detailQuery.data?.session.model_override || defaultModel
  const modelsQuery = useProviderModels(defaultProvider)
  const supportsVision =
    modelsQuery.data?.supported && effectiveModel
      ? (modelsQuery.data.models.find((m) => m.id === effectiveModel)?.supports_vision ?? null)
      : null

  const attachments = useDraftAttachments({
    sessionId,
    limits: configQuery.data?.global.uploads,
    supportsVision,
    hasVisionFallback: Boolean(configQuery.data?.profile.vision_model),
  })

  // The turn-duration footer signs the reply with the session owner's bot.
  const profilesQuery = useProfiles()

  const updateModelMutation = useMutation({
    mutationFn: (nextModel: string) =>
      api.updateSession(sessionId, {
        model_override: nextModel === defaultModel ? "" : nextModel,
      }),
    onSuccess: (updatedSession) => {
      queryClient.setQueryData(
        ["session", sessionId],
        (prev: Awaited<ReturnType<typeof api.getSession>> | undefined) =>
          prev ? { ...prev, session: updatedSession } : prev,
      )
    },
    onError: (err) => {
      setSendError(err instanceof ApiClientError ? err.message : "Failed to switch model")
    },
  })

  const initialActiveRunId = detailQuery.data?.active_run?.id ?? null
  // Replay only the active run's journal; older servers without start_seq fall back to 0.
  const initialAfterSeq = initialActiveRunId
    ? (detailQuery.data?.active_run?.start_seq ?? 0)
    : (detailQuery.data?.latest_seq ?? 0)

  // Coalesce message_committed refetches: one trailing fetch per burst, not one per message.
  const refetchTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  useEffect(
    () => () => {
      if (refetchTimerRef.current) clearTimeout(refetchTimerRef.current)
    },
    [],
  )

  const stream = useSessionStream({
    sessionId,
    enabled: Boolean(detailQuery.data),
    initialAfterSeq,
    initialActiveRunId,
    initialRunStartedAt: detailQuery.data?.active_run?.started_at ?? null,
    onMessageCommitted: () => {
      setSteering(false)
      if (refetchTimerRef.current) clearTimeout(refetchTimerRef.current)
      refetchTimerRef.current = setTimeout(() => {
        refetchTimerRef.current = null
        queryClient.invalidateQueries({ queryKey: ["session", sessionId] })
      }, 300)
    },
    onSessionUpdated: (ev) => {
      queryClient.invalidateQueries({ queryKey: ["sessions"] })
      if (ev.target_session_id === sessionId) {
        queryClient.setQueryData(
          ["session", sessionId],
          (prev: Awaited<ReturnType<typeof api.getSession>> | undefined) => {
            if (!prev) return prev
            return {
              ...prev,
              session: {
                ...prev.session,
                ...(ev.title !== undefined ? { title: ev.title } : {}),
                ...(ev.archived !== undefined ? { archived: ev.archived } : {}),
                ...(ev.model_override !== undefined ? { model_override: ev.model_override } : {}),
              },
            }
          },
        )
      }
    },
    onSessionDeleted: (ev) => {
      queryClient.invalidateQueries({ queryKey: ["sessions"] })
      if (ev.target_session_id === sessionId) {
        queryClient.removeQueries({ queryKey: ["session", sessionId] })
        navigate({ to: "/" })
      }
    },
    onRunSettled: () => {
      if (refetchTimerRef.current) {
        clearTimeout(refetchTimerRef.current)
        refetchTimerRef.current = null
      }
      queryClient.invalidateQueries({ queryKey: ["session", sessionId] })
      queryClient.invalidateQueries({ queryKey: ["sessions"] })
      queryClient.invalidateQueries({ queryKey: ["session-queue", sessionId] })
      setSteering(false)
    },
    onQueueChanged: () => {
      queryClient.invalidateQueries({ queryKey: ["session-queue", sessionId] })
    },
  })

  const sendMutation = useMutation({
    mutationFn: (parts: ContentPart[]) => api.sendMessage(sessionId, { parts }),
    onSuccess: () => {
      setDraft("")
      attachments.clear()
      setSendError(null)
      queryClient.invalidateQueries({ queryKey: ["session", sessionId] })
      queryClient.invalidateQueries({ queryKey: ["sessions"] })
      requestAnimationFrame(() => scrollToEnd({ behavior: "smooth" }))
    },
    onError: (err) => {
      setSendError(err instanceof ApiClientError ? err.message : "Failed to send message")
    },
  })

  const steerMutation = useMutation({
    mutationFn: (parts: ContentPart[]) => api.steerSession(sessionId, { parts }),
    onSuccess: () => {
      setDraft("")
      attachments.clear()
      setSendError(null)
      setSteering(true)
      queryClient.invalidateQueries({ queryKey: ["session", sessionId] })
      requestAnimationFrame(() => scrollToEnd({ behavior: "smooth" }))
    },
    onError: (err) => {
      setSendError(err instanceof ApiClientError ? err.message : "Failed to steer the run")
    },
  })

  const retryMutation = useMutation({
    mutationFn: () => api.retrySession(sessionId),
    onSuccess: () => {
      setSendError(null)
      queryClient.invalidateQueries({ queryKey: ["session", sessionId] })
      queryClient.invalidateQueries({ queryKey: ["sessions"] })
      requestAnimationFrame(() => scrollToEnd({ behavior: "smooth" }))
    },
    onError: (err) => {
      setSendError(err instanceof ApiClientError ? err.message : "Failed to retry")
    },
  })

  const queueMutation = useMutation({
    mutationFn: (parts: ContentPart[]) => api.sendMessage(sessionId, { parts }, { queue: true }),
    onSuccess: () => {
      setDraft("")
      attachments.clear()
      setSendError(null)
      queryClient.invalidateQueries({ queryKey: ["session-queue", sessionId] })
    },
    onError: (err) => {
      setSendError(err instanceof ApiClientError ? err.message : "Failed to queue message")
    },
  })

  const cancelMutation = useMutation({
    mutationFn: (runId: string) => api.cancelRun(runId),
  })

  const messages = detailQuery.data?.messages ?? []
  const queuedMessages = queueQuery.data ?? []

  // Group compaction checkpoints by the message present when compaction ran.
  // Legacy sessions compacted before `session_compactions` existed fall back
  // to a single checkpoint at `session.summary_through_message_id`.
  const { compactionsAfterMessage, latestCompactionId } = useMemo(() => {
    const list: SessionCompactionRecord[] =
      detailQuery.data?.compactions && detailQuery.data.compactions.length > 0
        ? detailQuery.data.compactions
        : detailQuery.data?.session.summary_through_message_id
          ? [
              {
                id: `legacy-${detailQuery.data.session.summary_through_message_id}`,
                session_id: detailQuery.data.session.id,
                after_message_id: detailQuery.data.session.summary_through_message_id,
                through_message_id: detailQuery.data.session.summary_through_message_id,
                compacted_messages: 0,
                summary_chars: detailQuery.data.session.summary?.length ?? 0,
                mode: "auto",
                created_at: detailQuery.data.session.updated_at,
              },
            ]
          : []

    const byMessage = new Map<string, SessionCompactionRecord[]>()
    for (const c of list) {
      const bucket = byMessage.get(c.after_message_id)
      if (bucket) {
        bucket.push(c)
      } else {
        byMessage.set(c.after_message_id, [c])
      }
    }
    return {
      compactionsAfterMessage: byMessage,
      latestCompactionId: list.at(-1)?.id ?? null,
    }
  }, [detailQuery.data])

  const toolResultMap = useMemo(() => {
    const map = new Map<string, { content: string; is_error: boolean }>()
    for (const msg of messages) {
      for (const part of msg.parts) {
        if (part.type === "tool_result") {
          map.set(part.tool_call_id, {
            content: part.content,
            is_error: part.is_error,
          })
        }
      }
    }
    return map
  }, [messages])

  const committedToolCallIds = useMemo(() => {
    const ids = new Set<string>()
    for (const msg of messages) {
      for (const part of msg.parts) {
        if (part.type === "tool_call") ids.add(part.id)
      }
    }
    return ids
  }, [messages])

  const liveToolsById = useMemo(() => {
    const map = new Map<string, LiveToolCall>()
    for (const tc of stream.toolCalls) {
      map.set(tc.id, tc)
    }
    return map
  }, [stream.toolCalls])

  // Avoid duplicating tool calls already persisted in messages during live multi-turn streaming
  const liveUncommittedTools = useMemo<LiveToolCall[]>(
    () => stream.toolCalls.filter((tc) => !committedToolCallIds.has(tc.id)),
    [stream.toolCalls, committedToolCallIds],
  )

  // The live block swaps out (instead of collapsing, which made the conversation
  // scroll up at the end of a turn) once its committed message has actually
  // rendered: the refetch and the hide land in the same React commit.
  const liveTurnRendered =
    stream.lastCommittedId !== null &&
    messages.some((m) => m.id === stream.lastCommittedId) &&
    liveUncommittedTools.length === 0

  const runs = detailQuery.data?.runs
  const activeRunIdForBadges = stream.activeRunId ?? detailQuery.data?.active_run?.id ?? null
  const { lastCompletion } = stream

  // Final per-turn duration, keyed by the last assistant message of each finished run.
  const turnDurationByMessageId = useMemo(() => {
    const durations = new Map<string, TurnDuration>()
    for (const run of runs ?? []) {
      if (run.id === activeRunIdForBadges) continue
      if (run.status !== "completed" && run.status !== "cancelled" && run.status !== "failed")
        continue
      const durationMs =
        typeof run.duration_ms === "number"
          ? run.duration_ms
          : lastCompletion?.runId === run.id
            ? lastCompletion.durationMs
            : null
      if (durationMs === null) continue
      durations.set(run.id, { status: run.status, durationMs })
    }
    // Event duration is authoritative and available before the detail refetch lands.
    if (lastCompletion && !durations.has(lastCompletion.runId)) {
      durations.set(lastCompletion.runId, {
        status: "completed",
        durationMs: lastCompletion.durationMs,
      })
    }

    const lastAssistantByRun = new Map<string, string>()
    for (const msg of messages) {
      if (msg.role === "assistant" && msg.run_id) lastAssistantByRun.set(msg.run_id, msg.id)
    }

    const byMessage = new Map<string, TurnDuration>()
    for (const [runId, duration] of durations) {
      const messageId = lastAssistantByRun.get(runId)
      if (messageId) byMessage.set(messageId, duration)
    }
    return byMessage
  }, [runs, messages, activeRunIdForBadges, lastCompletion])

  const lastUserMessageId = useMemo(() => {
    for (let i = messages.length - 1; i >= 0; i--) {
      if (messages[i].role === "user") {
        return messages[i].id
      }
    }
    return null
  }, [messages])

  const lastAssistantMessageId = useMemo(() => {
    for (let i = messages.length - 1; i >= 0; i--) {
      if (messages[i].role === "assistant") {
        return messages[i].id
      }
    }
    return null
  }, [messages])

  const cronOutputMessage = useMemo(() => selectCronOutputMessage(messages), [messages])

  // Stable composer props: token deltas re-render this view, not the composer.
  const isRunning = stream.isRunning || Boolean(detailQuery.data?.active_run)
  const effectiveRunId = stream.activeRunId ?? detailQuery.data?.active_run?.id ?? null
  const { mutate: sendMutate, isPending: sendPending } = sendMutation
  const { mutate: steerMutate } = steerMutation
  const { mutate: queueMutate } = queueMutation
  const { mutate: cancelMutate } = cancelMutation
  const { mutate: updateModelMutate } = updateModelMutation

  const selectModel = useCallback((next: string) => updateModelMutate(next), [updateModelMutate])

  const submit = useCallback(() => {
    if ((!draft.trim() && attachments.readyCount === 0) || sendPending) return
    const parts = attachments.buildParts(draft)
    if (isRunning) {
      steerMutate(parts)
    } else {
      sendMutate(parts)
    }
  }, [draft, attachments, isRunning, sendPending, sendMutate, steerMutate])

  const queueIt = useCallback(() => {
    if (!draft.trim() && attachments.readyCount === 0) return
    if (isRunning) {
      queueMutate(attachments.buildParts(draft))
    } else {
      submit()
    }
  }, [draft, attachments, isRunning, queueMutate, submit])

  const stopRun = useCallback(() => {
    if (effectiveRunId) cancelMutate(effectiveRunId)
  }, [effectiveRunId, cancelMutate])

  const pendingSecrets = useMemo(() => {
    if (!isRunning) return []
    const byId = new Map<string, (typeof stream.pendingSecrets)[number]>()
    for (const req of detailQuery.data?.pending_secrets ?? []) {
      if (!resolvedSecretIds.has(req.request_id)) byId.set(req.request_id, req)
    }
    for (const req of stream.pendingSecrets) {
      if (!resolvedSecretIds.has(req.request_id)) byId.set(req.request_id, req)
    }
    return [...byId.values()]
  }, [isRunning, detailQuery.data?.pending_secrets, stream.pendingSecrets, resolvedSecretIds])

  const handleSecretResolved = useCallback(
    (requestId: string) => {
      setResolvedSecretIds((prev) => {
        const next = new Set(prev)
        next.add(requestId)
        return next
      })
      queryClient.invalidateQueries({ queryKey: ["session", sessionId] })
    },
    [queryClient, sessionId],
  )

  const sessionModel = detailQuery.data?.session.model_override || defaultModel
  const composerInfo = useMemo(
    () => (
      <SessionInfoButton
        runs={detailQuery.data?.runs ?? []}
        contextTokens={detailQuery.data?.estimated_context_tokens}
        thresholdTokens={configQuery.data?.profile.context.compaction_threshold_tokens ?? null}
        compactionPercent={configQuery.data?.profile.context.compaction_percent}
        windowOverride={configQuery.data?.profile.context.context_window_tokens}
        provider={configQuery.data?.profile.model.provider}
        model={sessionModel}
      />
    ),
    [detailQuery.data, configQuery.data, sessionModel],
  )

  // A failed run (provider error, tool cap, …) is persisted in `runs` (column
  // `runs.error` + `run_failed` event), so the banner survives reloads; offer
  // retry (re-send the last user prompt as-is) or resume actions.
  const failedRun = !isRunning && runs?.at(-1)?.status === "failed" ? runs.at(-1) : null
  const timeline = useMemo(
    () =>
      buildChatTimeline({
        messages,
        compactionsAfterMessage,
        liveUncommittedTools,
        liveThinking: stream.thinking,
        includeLiveTools: isRunning && !liveTurnRendered && !failedRun && !stream.text,
      }),
    [
      messages,
      compactionsAfterMessage,
      liveUncommittedTools,
      stream.thinking,
      stream.text,
      isRunning,
      liveTurnRendered,
      failedRun,
    ],
  )
  const remainingLiveTools = timeline.consumedLiveTools ? [] : liveUncommittedTools
  const remainingLiveThinking = timeline.consumedLiveThinking ? "" : stream.thinking

  if (detailQuery.isLoading) {
    return (
      <div className="mx-auto flex h-full w-full max-w-3xl flex-col gap-4 p-4 md:p-6">
        <Skeleton className="ml-auto h-10 w-56 rounded-2xl" />
        <Skeleton className="h-24 w-full rounded-xl" />
      </div>
    )
  }

  if (detailQuery.isError || !detailQuery.data) {
    return (
      <div className="mx-auto w-full max-w-2xl p-4 py-8 md:p-6">
        <Alert variant="destructive">
          <WarningCircleIcon className="size-4" />
          <AlertDescription>Session not found or failed to load.</AlertDescription>
        </Alert>
      </div>
    )
  }

  const turnProfile = (profilesQuery.data ?? []).find(
    (p) => p.slug === detailQuery.data!.profile_slug,
  )
  // Run failures render in the thread (persisted failedRun banner); the
  // composer alert stays for send/steer failures only, to avoid duplicates.
  const displayError = sendError

  const session = detailQuery.data.session
  const cronSession = isCronSession(session)
  const cronViewMode: CronViewMode = !cronSession
    ? "thread"
    : (cronViewOverride ?? defaultCronViewMode(session, messages))
  const isSimplifiedCron = cronSession && cronViewMode === "simplified"

  return (
    <div className="flex h-full min-h-0 flex-1 flex-col overflow-hidden">
      {cronSession && (
        <div
          className={
            isSimplifiedCron
              ? "flex shrink-0 items-center justify-end px-4 pt-2.5 md:px-6"
              : "flex shrink-0 items-center justify-between gap-3 border-b border-border/60 bg-background/80 px-4 py-2 backdrop-blur-sm md:px-6"
          }
        >
          {!isSimplifiedCron && (
            <div className="flex min-w-0 items-center gap-2 text-xs text-muted-foreground">
              <ClockIcon className="size-3.5 shrink-0" weight="duotone" />
              <span className="truncate font-medium text-foreground/85">
                {cleanCronTitle(session.title)}
              </span>
            </div>
          )}
          <Button
            variant="ghost"
            size="xs"
            className="gap-1.5 text-muted-foreground hover:text-foreground"
            onClick={() => setCronViewOverride(isSimplifiedCron ? "thread" : "simplified")}
            aria-label={isSimplifiedCron ? "Switch to full thread" : "Switch to simplified view"}
          >
            {isSimplifiedCron ? (
              <>
                <ChatTextIcon className="size-3.5" />
                <span>Full thread</span>
              </>
            ) : (
              <>
                <ArticleIcon className="size-3.5" />
                <span>Simplified</span>
              </>
            )}
          </Button>
        </div>
      )}

      {isSimplifiedCron ? (
        <CronResultView
          session={session}
          outputMessage={cronOutputMessage}
          isRunning={isRunning}
          streamText={stream.text}
          runStartedAt={stream.runStartedAt ?? detailQuery.data.active_run?.started_at ?? null}
          failedRun={failedRun}
          turnDuration={
            cronOutputMessage ? turnDurationByMessageId.get(cronOutputMessage.id) : undefined
          }
          turnProfile={turnProfile}
          onSwitchToThread={() => setCronViewOverride("thread")}
          onRetry={() => retryMutation.mutate()}
          isRetrying={retryMutation.isPending || sendMutation.isPending}
        />
      ) : (
        <>
          {/* Messages via official shadcn AI Elements MessageScroller */}
          <MessageScroller className="min-h-0 flex-1">
            <MessageScrollerViewport aria-label="Chat messages" className="px-4 md:px-6">
              <MessageScrollerContent className="mx-auto w-full max-w-3xl py-4 pb-8">
                {timeline.items.length === 0 && !isRunning ? (
                  <Empty className="border-0 py-12">
                    <EmptyDescription>Send a message to start this conversation.</EmptyDescription>
                  </Empty>
                ) : (
                  timeline.items.map((item) => {
                    if (item.kind === "compaction") {
                      return (
                        <CompactionCheckpoint
                          key={item.id}
                          compaction={item.compaction}
                          summary={
                            item.compaction.id === latestCompactionId
                              ? detailQuery.data.session.summary
                              : null
                          }
                        />
                      )
                    }

                    if (item.kind === "tool_group") {
                      const resolvedSteps: ResolvedToolGroupStep[] = item.steps.map((step) => {
                        if (step.kind === "thinking") {
                          return step
                        }
                        const res = toolResultMap.get(step.id)
                        const live = res ? undefined : (step.live ?? liveToolsById.get(step.id))
                        return {
                          kind: "tool_call",
                          id: step.id,
                          name: step.name,
                          args: step.arguments,
                          output: res ? res.content : live?.output,
                          status: res
                            ? res.is_error
                              ? "error"
                              : "done"
                            : (live?.status ?? "running"),
                        }
                      })
                      const groupDuration = item.lastMessageId
                        ? turnDurationByMessageId.get(item.lastMessageId)
                        : undefined
                      return (
                        <MessageScrollerItem key={item.id} messageId={item.id}>
                          <Message align="start">
                            <MessageContent>
                              <ToolCallGroupTrace steps={resolvedSteps} />
                              {groupDuration && (
                                <MessageFooter className="gap-1 tabular-nums">
                                  <TurnDurationFooter
                                    duration={groupDuration}
                                    profile={turnProfile}
                                    paused={item.lastMessageId !== lastAssistantMessageId}
                                  />
                                </MessageFooter>
                              )}
                            </MessageContent>
                          </Message>
                        </MessageScrollerItem>
                      )
                    }

                    const msg = item.message
                    const hasPendingToolCall =
                      !item.omitToolCalls &&
                      liveToolsById.size > 0 &&
                      msg.role === "assistant" &&
                      msg.parts.some((p) => p.type === "tool_call" && !toolResultMap.has(p.id))
                    return (
                      <MessageRow
                        key={msg.id}
                        message={msg}
                        toolResultMap={toolResultMap}
                        liveToolsById={hasPendingToolCall ? liveToolsById : undefined}
                        isStickyUser={msg.id === lastUserMessageId}
                        omitToolCalls={item.omitToolCalls}
                        omitThinking={item.omitThinking}
                        turnDuration={turnDurationByMessageId.get(msg.id)}
                        turnProfile={turnProfile}
                        turnPaused={msg.id !== lastAssistantMessageId}
                      />
                    )
                  })
                )}

                {failedRun && (
                  <MessageScrollerItem messageId={`failed-${failedRun.id}`}>
                    <Alert variant="destructive" className="mx-auto max-w-2xl">
                      <WarningCircleIcon className="size-4" />
                      <AlertTitle>Le tour a échoué</AlertTitle>
                      <AlertDescription className="break-all">
                        {failedRun.error ?? "Erreur inconnue"}
                      </AlertDescription>
                      <div className="col-span-full mt-1 flex gap-2">
                        <Button
                          variant="outline"
                          size="sm"
                          className="h-7"
                          disabled={retryMutation.isPending || sendMutation.isPending}
                          onClick={() => retryMutation.mutate()}
                        >
                          <ArrowClockwiseIcon weight="duotone" className="size-4" />
                          Réessayer
                        </Button>
                        <Button
                          variant="outline"
                          size="sm"
                          className="h-7"
                          disabled={sendMutation.isPending || retryMutation.isPending}
                          onClick={() =>
                            sendMutation.mutate([
                              { type: "text", text: "Continue the task from where you left off." },
                            ])
                          }
                        >
                          Reprendre
                        </Button>
                      </div>
                    </Alert>
                  </MessageScrollerItem>
                )}

                {isRunning && !liveTurnRendered && (
                  <MessageScrollerItem
                    messageId={effectiveRunId ? `streaming-${effectiveRunId}` : "streaming"}
                  >
                    <Message align="start">
                      <MessageContent>
                        {remainingLiveThinking && (
                          <ReasoningTrace text={remainingLiveThinking} streaming />
                        )}
                        {remainingLiveTools.length > 0 && (
                          <ToolCallGroupTrace
                            steps={remainingLiveTools.map<ResolvedToolGroupStep>((tc) => ({
                              kind: "tool_call",
                              id: tc.id,
                              name: tc.name,
                              args: tc.arguments,
                              output: tc.output,
                              status: tc.status,
                            }))}
                          />
                        )}
                        {!stream.thinking && !stream.text && liveUncommittedTools.length === 0 && (
                          <Trace>
                            <TraceLine status="running">
                              <TraceIcon>
                                <ThinkingOrb state="composing" size={20} />
                              </TraceIcon>
                              <TraceTitle>Thinking</TraceTitle>
                            </TraceLine>
                          </Trace>
                        )}
                        {stream.text && (
                          <Bubble variant="ghost">
                            <BubbleContent className="w-full">
                              <MarkdownMessage content={stream.text} isStreaming={isRunning} />
                            </BubbleContent>
                          </Bubble>
                        )}
                        <LiveTurnTimer
                          startedAt={
                            stream.runStartedAt ?? detailQuery.data.active_run?.started_at ?? null
                          }
                          profile={turnProfile}
                        />
                      </MessageContent>
                    </Message>
                  </MessageScrollerItem>
                )}
              </MessageScrollerContent>
            </MessageScrollerViewport>
            <UserMessageRail messages={messages} />
            <MessageScrollerButton
              direction="end"
              behavior="smooth"
              className="rounded-full shadow-md"
            />
          </MessageScroller>

          <SecretPromptBar
            runId={effectiveRunId}
            requests={pendingSecrets}
            onResolved={handleSecretResolved}
          />

          <QueuedMessages
            sessionId={sessionId}
            queuedMessages={queuedMessages}
            isRunning={isRunning}
            onError={(msg) => setSendError(msg)}
            onDrained={() => setSendError(null)}
          />

          {/* Error + Composer */}
          <PromptComposer
            value={draft}
            onChange={setDraft}
            onSubmit={submit}
            onQueue={queueIt}
            onStop={effectiveRunId ? stopRun : undefined}
            isRunning={isRunning}
            isSubmitting={sendPending}
            isSteering={steering}
            error={displayError}
            provider={defaultProvider}
            selectedModel={sessionModel}
            defaultModel={defaultModel}
            onSelectModel={selectModel}
            attachments={attachments.items}
            onAddFiles={attachments.addFiles}
            onRemoveAttachment={attachments.remove}
            isUploadingAttachments={attachments.isUploading}
            attachmentError={attachments.error}
            visionSupported={supportsVision}
            hasVisionFallback={Boolean(configQuery.data?.profile.vision_model)}
            info={composerInfo}
          />
        </>
      )}
    </div>
  )
}

export function SessionChatView({ sessionId }: { sessionId: string }) {
  return (
    <MessageScrollerProvider autoScroll defaultScrollPosition="end">
      <SessionChatInner sessionId={sessionId} />
    </MessageScrollerProvider>
  )
}
