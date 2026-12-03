import {
  ArrowUpIcon,
  BellIcon,
  BookOpenIcon,
  BrainIcon,
  ClockIcon,
  CodeIcon,
  EyeIcon,
  FileTextIcon,
  GearIcon,
  GlobeIcon,
  MagnifyingGlassIcon,
  PlugsConnectedIcon,
  StopIcon,
  TerminalIcon,
  TimerIcon,
  WarningCircleIcon,
  WrenchIcon,
} from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import { type FormEvent, type KeyboardEvent, useEffect, useMemo, useState } from "react"

import { HighlightedCodeBlock, MarkdownMessage } from "@/components/MarkdownMessage"
import { ChatModelSelector } from "@/components/ModelSelector"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { Bubble, BubbleContent } from "@/components/ui/bubble"
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupText,
  InputGroupTextarea,
} from "@/components/ui/input-group"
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
import {
  Trace,
  TraceCollapsible,
  TraceCollapsibleContent,
  TraceCollapsibleTrigger,
  TraceIcon,
  TraceLine,
  TraceTitle,
} from "@/components/ui/trace"
import { ApiClientError, type MessageRecord, type QueuedMessageRecord, api } from "@/lib/api"
import { formatElapsedSince, formatTurnDuration } from "@/lib/duration"
import { type LiveToolCall, useSessionStream } from "@/lib/stream"

function toolIconFor(name: string) {
  switch (name) {
    case "terminal":
      return <TerminalIcon />
    case "execute_code":
      return <CodeIcon />
    case "read_file":
    case "write_file":
    case "patch":
      return <FileTextIcon />
    case "search_files":
    case "session_search":
    case "session_read":
      return <MagnifyingGlassIcon />
    case "memory_read":
    case "memory_write":
      return <BrainIcon weight="duotone" />
    case "skill_view":
    case "skill_manage":
      return <BookOpenIcon />
    case "config_read":
    case "config_patch":
      return <GearIcon />
    case "vision_analyze":
      return <EyeIcon />
    case "web_fetch":
    case "web_search":
      return <GlobeIcon />
    case "notify":
      return <BellIcon />
    case "cron_manage":
      return <ClockIcon />
    case "mcp_reload":
      return <PlugsConnectedIcon />
    default:
      return name.startsWith("mcp__") ? <PlugsConnectedIcon /> : <WrenchIcon />
  }
}

function summarizeToolCall(name: string, args: unknown): string {
  const obj = typeof args === "object" && args !== null ? (args as Record<string, unknown>) : {}
  const str = (key: string) => (typeof obj[key] === "string" ? obj[key] : "")
  const clip = (s: string, max = 56) => (s.length > max ? `${s.slice(0, max)}...` : s)

  switch (name) {
    case "terminal":
      return str("command") ? `Ran ${clip(str("command"))}` : "Terminal command"
    case "execute_code":
      return "Executed Python code"
    case "read_file":
      return str("path") ? `Read ${clip(str("path"))}` : "Read file"
    case "write_file":
      return str("path") ? `Write ${clip(str("path"))}` : "Write file"
    case "patch":
      return str("path") ? `Patch ${clip(str("path"))}` : "Patch file"
    case "search_files":
      return str("pattern") ? `Search "${clip(str("pattern"), 40)}"` : "Search files"
    case "memory_read":
      return str("target") ? `Read ${str("target")}` : "Read memory"
    case "memory_write":
      return str("target") ? `Update ${str("target")}` : "Update memory"
    case "skill_view":
      return str("name") ? `View skill ${str("name")}` : "List skills"
    case "skill_manage":
      return `Skill ${str("action")} ${str("name")}`.trim()
    case "session_search":
      return str("query") ? `Search sessions "${clip(str("query"), 40)}"` : "Search sessions"
    case "session_read":
      return "Read past session"
    case "config_read":
      return `Read ${str("scope") || "profile"} config`
    case "config_patch":
      return `Patch ${str("scope") || "profile"} config`
    case "vision_analyze":
      return str("image") ? `Analyze image ${clip(str("image"), 40)}` : "Analyze image"
    case "web_fetch":
      return str("url") ? `Fetch ${clip(str("url"), 48)}` : "Fetch web page"
    case "web_search":
      return str("query") ? `Search web "${clip(str("query"), 44)}"` : "Web search"
    case "notify":
      return str("title") ? `Notify "${clip(str("title"), 40)}"` : "Send notification"
    case "cron_manage":
      return `Cron ${str("action")} ${str("name") || str("id")}`.trim()
    case "mcp_reload":
      return "Reload MCP servers"
    default:
      if (name.startsWith("mcp__")) {
        const parts = name.slice(5).split("__")
        return parts.length >= 2 ? `MCP ${parts[0]} · ${parts.slice(1).join("__")}` : name
      }
      return name
  }
}

function ToolCallTrace({
  name,
  args,
  output,
  status,
}: {
  name: string
  args: unknown
  output?: string
  status?: "running" | "done" | "error"
}) {
  const formattedArgs = useMemo(() => {
    try {
      return JSON.stringify(args ?? {}, null, 2)
    } catch {
      return "[unserializable args]"
    }
  }, [args])

  const traceStatus = status === "running" ? "running" : status === "error" ? "error" : undefined

  return (
    <Trace>
      <TraceCollapsible defaultOpen={false}>
        <TraceCollapsibleTrigger>
          <TraceLine status={traceStatus}>
            <TraceIcon>{toolIconFor(name)}</TraceIcon>
            <TraceTitle>{summarizeToolCall(name, args)}</TraceTitle>
          </TraceLine>
        </TraceCollapsibleTrigger>
        <TraceCollapsibleContent className="space-y-2">
          <HighlightedCodeBlock
            code={formattedArgs}
            language="json"
            title={`${name} · input`}
            wrap
            contentClassName="max-h-48"
          />
          {output !== undefined && output.length > 0 && (
            <HighlightedCodeBlock
              code={output}
              language="ansi"
              title={status === "error" ? "error" : "output"}
              variant={status === "error" ? "destructive" : "default"}
              wrap
              isIncomplete={status === "running"}
              contentClassName="max-h-64"
            />
          )}
        </TraceCollapsibleContent>
      </TraceCollapsible>
    </Trace>
  )
}

function ReasoningTrace({ text, streaming = false }: { text: string; streaming?: boolean }) {
  return (
    <Trace>
      <TraceCollapsible defaultOpen={false}>
        <TraceCollapsibleTrigger>
          <TraceLine status={streaming ? "running" : undefined}>
            <TraceIcon>
              <BrainIcon weight="duotone" />
            </TraceIcon>
            <TraceTitle>{streaming ? "Thinking" : "Thought"}</TraceTitle>
          </TraceLine>
        </TraceCollapsibleTrigger>
        <TraceCollapsibleContent className="font-mono text-xs whitespace-pre-wrap">
          {text}
        </TraceCollapsibleContent>
      </TraceCollapsible>
    </Trace>
  )
}

interface TurnDuration {
  status: "completed" | "cancelled" | "failed"
  durationMs: number
}

/** Discreet final badge rendered under the last assistant message of a finished turn. */
function TurnDurationFooter({ duration }: { duration: TurnDuration }) {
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
function LiveTurnTimer({ startedAt }: { startedAt: string | null }) {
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

function MessageRow({
  message,
  toolResultMap,
  isStickyUser = false,
  turnDuration,
}: {
  message: MessageRecord
  toolResultMap: Map<string, { content: string; is_error: boolean }>
  isStickyUser?: boolean
  turnDuration?: TurnDuration
}) {
  if (message.role === "tool") {
    // Tool results are paired directly with their parent assistant ToolCall traces
    return null
  }

  const isUser = message.role === "user"
  const thinking = message.parts
    .filter((p) => p.type === "thinking")
    .map((p) => p.text)
    .join("\n")
  const text = message.parts
    .filter((p) => p.type === "text")
    .map((p) => p.text)
    .join("\n")
  const toolCalls = message.parts.filter((p) => p.type === "tool_call")

  if (isUser) {
    return (
      <MessageScrollerItem
        messageId={message.id}
        scrollAnchor
        className={
          isStickyUser
            ? "sticky top-0 z-10 -mx-4 bg-background/85 px-4 py-2 backdrop-blur-md [content-visibility:visible] md:-mx-6 md:px-6"
            : undefined
        }
      >
        <Message align="end">
          <MessageContent>
            <Bubble align="end" variant="default">
              <BubbleContent
                className={
                  isStickyUser
                    ? "max-h-28 overflow-y-auto whitespace-pre-wrap"
                    : "whitespace-pre-wrap"
                }
              >
                {text}
              </BubbleContent>
            </Bubble>
          </MessageContent>
        </Message>
      </MessageScrollerItem>
    )
  }

  return (
    <MessageScrollerItem messageId={message.id}>
      <Message align="start">
        <MessageContent>
          {thinking && <ReasoningTrace text={thinking} />}
          {toolCalls.map((tc) => {
            const res = toolResultMap.get(tc.id)
            return (
              <ToolCallTrace
                key={tc.id}
                name={tc.name}
                args={tc.arguments}
                output={res?.content}
                status={res ? (res.is_error ? "error" : "done") : "running"}
              />
            )
          })}
          {text && (
            <Bubble variant="ghost">
              <BubbleContent className="w-full">
                <MarkdownMessage content={text} />
              </BubbleContent>
            </Bubble>
          )}
          {turnDuration && <TurnDurationFooter duration={turnDuration} />}
        </MessageContent>
      </Message>
    </MessageScrollerItem>
  )
}

interface PromptComposerProps {
  value: string
  onChange: (value: string) => void
  onSubmit: () => void
  onQueue?: () => void
  onStop?: () => void
  isRunning?: boolean
  isSubmitting?: boolean
  isSteering?: boolean
  error?: string | null
  placeholder?: string
  provider?: string
  selectedModel?: string
  defaultModel?: string
  onSelectModel?: (modelId: string) => void
}

function PromptComposer({
  value,
  onChange,
  onSubmit,
  onQueue,
  onStop,
  isRunning = false,
  isSubmitting = false,
  isSteering = false,
  error,
  placeholder = "Message Zhermex...",
  provider = "",
  selectedModel = "",
  defaultModel = "",
  onSelectModel,
}: PromptComposerProps) {
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault()
      if (e.metaKey || e.ctrlKey) {
        if (onQueue) {
          onQueue()
        } else {
          onSubmit()
        }
      } else {
        onSubmit()
      }
    }
  }

  const queueHint = onQueue
    ? "Enter to send · Cmd/Ctrl+Enter to queue"
    : "Enter to send · Shift+Enter for newline"

  return (
    <div className="shrink-0 px-4 pt-2 pb-[max(1rem,env(safe-area-inset-bottom))] md:px-6 md:pb-5">
      <div className="mx-auto w-full max-w-3xl">
        {error && (
          <Alert variant="destructive" className="mb-2.5">
            <WarningCircleIcon className="size-4" />
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        )}
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault()
            onSubmit()
          }}
        >
          <InputGroup className="bg-card shadow-xs">
            <InputGroupTextarea
              value={value}
              onChange={(e) => onChange(e.target.value)}
              onKeyDown={onKeyDown}
              placeholder={
                isSteering ? "Steering..." : isRunning ? "Steer the agent..." : placeholder
              }
              className="max-h-40 min-h-12 px-3 pt-2.5 pb-1"
            />
            <InputGroupAddon align="block-end" className="justify-between gap-2 pt-1 pb-2">
              <div className="flex min-w-0 items-center gap-2">
                {onSelectModel && (selectedModel || defaultModel) && (
                  <ChatModelSelector
                    provider={provider}
                    value={selectedModel || defaultModel}
                    defaultModel={defaultModel}
                    onChange={onSelectModel}
                    disabled={isRunning}
                  />
                )}
                <InputGroupText className="hidden text-[11px] sm:inline">
                  {queueHint}
                </InputGroupText>
              </div>
              <div className="ml-auto flex items-center gap-1.5">
                {isRunning && onStop && (
                  <InputGroupButton
                    type="button"
                    variant="destructive"
                    size="icon-sm"
                    className="rounded-full"
                    title="Stop generation"
                    aria-label="Stop generation"
                    onClick={onStop}
                  >
                    <StopIcon className="size-4" weight="fill" />
                  </InputGroupButton>
                )}
                {(!isRunning || value.trim()) && (
                  <InputGroupButton
                    type="submit"
                    variant="default"
                    size="icon-sm"
                    className="rounded-full"
                    disabled={!value.trim() || isSubmitting}
                    title={isRunning ? "Steer now" : "Send message"}
                    aria-label={isRunning ? "Steer now" : "Send message"}
                  >
                    <ArrowUpIcon className="size-4" weight="bold" />
                  </InputGroupButton>
                )}
              </div>
            </InputGroupAddon>
          </InputGroup>
        </form>
      </div>
    </div>
  )
}

export function NewChatView() {
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const [draft, setDraft] = useState("")
  const [overrideModel, setOverrideModel] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  const configQuery = useQuery({
    queryKey: ["config"],
    queryFn: api.getConfig,
    staleTime: 60_000,
  })

  const defaultProvider = configQuery.data?.profile.model.provider ?? ""
  const defaultModel = configQuery.data?.profile.model.name ?? ""
  const selectedModel = overrideModel ?? defaultModel

  const startMutation = useMutation({
    mutationFn: async (prompt: string) => {
      const modelForSession =
        overrideModel && overrideModel !== defaultModel ? overrideModel : undefined
      const session = await api.createSession(undefined, modelForSession)
      await api.sendMessage(session.id, prompt)
      return session
    },
    onSuccess: (session) => {
      setDraft("")
      setOverrideModel(null)
      setError(null)
      queryClient.invalidateQueries({ queryKey: ["sessions"] })
      navigate({ to: "/sessions/$sessionId", params: { sessionId: session.id } })
    },
    onError: (err) => {
      setError(err instanceof ApiClientError ? err.message : "Failed to start chat")
    },
  })

  const submit = () => {
    const trimmed = draft.trim()
    if (!trimmed || startMutation.isPending) return
    startMutation.mutate(trimmed)
  }

  return (
    <div className="flex h-full min-h-0 flex-1 flex-col justify-between overflow-hidden">
      <div className="flex min-h-0 flex-1 items-center justify-center px-4">
        <Empty className="border-0">
          <EmptyHeader>
            <EmptyMedia variant="icon" className="size-12 rounded-xl bg-primary/15 text-primary">
              <BrainIcon className="size-6" weight="duotone" />
            </EmptyMedia>
            <EmptyTitle className="text-lg">Zhermex</EmptyTitle>
            <EmptyDescription>
              Ask anything. Runs execute asynchronously on the server with full access to your
              tools, memory, and skills.
            </EmptyDescription>
          </EmptyHeader>
        </Empty>
      </div>

      <PromptComposer
        value={draft}
        onChange={setDraft}
        onSubmit={submit}
        isSubmitting={startMutation.isPending}
        error={error}
        provider={defaultProvider}
        selectedModel={selectedModel}
        defaultModel={defaultModel}
        onSelectModel={(next) => setOverrideModel(next === defaultModel ? null : next)}
      />
    </div>
  )
}

function SessionChatInner({ sessionId }: { sessionId: string }) {
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const { scrollToEnd } = useMessageScroller()
  const [draft, setDraft] = useState("")
  const [sendError, setSendError] = useState<string | null>(null)
  const [steering, setSteering] = useState(false)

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
  const initialAfterSeq = initialActiveRunId ? 0 : (detailQuery.data?.latest_seq ?? 0)

  const stream = useSessionStream({
    sessionId,
    enabled: Boolean(detailQuery.data),
    initialAfterSeq,
    initialActiveRunId,
    initialRunStartedAt: detailQuery.data?.active_run?.started_at ?? null,
    onMessageCommitted: () => {
      queryClient.invalidateQueries({ queryKey: ["session", sessionId] })
      setSteering(false)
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
    mutationFn: (content: string) => api.sendMessage(sessionId, content),
    onSuccess: () => {
      setDraft("")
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
    mutationFn: (content: string) => api.steerSession(sessionId, content),
    onSuccess: () => {
      setDraft("")
      setSendError(null)
      setSteering(true)
      queryClient.invalidateQueries({ queryKey: ["session", sessionId] })
      requestAnimationFrame(() => scrollToEnd({ behavior: "smooth" }))
    },
    onError: (err) => {
      setSendError(err instanceof ApiClientError ? err.message : "Failed to steer the run")
    },
  })

  const queueMutation = useMutation({
    mutationFn: (content: string) => api.sendMessage(sessionId, content, { queue: true }),
    onSuccess: () => {
      setDraft("")
      setSendError(null)
      queryClient.invalidateQueries({ queryKey: ["session-queue", sessionId] })
    },
    onError: (err) => {
      setSendError(err instanceof ApiClientError ? err.message : "Failed to queue message")
    },
  })

  const removeQueuedMutation = useMutation({
    mutationFn: (messageId: string) => api.deleteQueuedMessage(sessionId, messageId),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ["session-queue", sessionId] }),
    onError: (err) => {
      setSendError(err instanceof ApiClientError ? err.message : "Failed to remove message")
    },
  })

  const drainQueueMutation = useMutation({
    mutationFn: () => api.drainSessionQueue(sessionId),
    onSuccess: () => {
      setSendError(null)
      queryClient.invalidateQueries({ queryKey: ["session-queue", sessionId] })
      queryClient.invalidateQueries({ queryKey: ["session", sessionId] })
    },
    onError: (err) => {
      setSendError(err instanceof ApiClientError ? err.message : "Failed to send queued messages")
    },
  })

  const cancelMutation = useMutation({
    mutationFn: (runId: string) => api.cancelRun(runId),
  })

  const messages = detailQuery.data?.messages ?? []
  const queuedMessages = queueQuery.data ?? []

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

  // Avoid duplicating tool calls already persisted in messages during live multi-turn streaming
  const liveUncommittedTools: LiveToolCall[] = stream.toolCalls.filter(
    (tc) => !committedToolCallIds.has(tc.id),
  )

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

  const { session } = detailQuery.data
  const effectiveRunId = stream.activeRunId ?? detailQuery.data.active_run?.id ?? null
  const isRunning = stream.isRunning || Boolean(detailQuery.data.active_run)
  const displayError = sendError ?? stream.error

  const submit = () => {
    const trimmed = draft.trim()
    if (!trimmed || sendMutation.isPending) return
    if (isRunning) {
      steerMutation.mutate(trimmed)
    } else {
      sendMutation.mutate(trimmed)
    }
  }

  const queueIt = () => {
    const trimmed = draft.trim()
    if (!trimmed) return
    if (isRunning) {
      queueMutation.mutate(trimmed)
    } else {
      submit()
    }
  }

  return (
    <div className="flex h-full min-h-0 flex-1 flex-col overflow-hidden">
      {/* Messages via official shadcn AI Elements MessageScroller */}
      <MessageScroller className="min-h-0 flex-1">
        <MessageScrollerViewport aria-label="Chat messages" className="px-4 md:px-6">
          <MessageScrollerContent className="mx-auto w-full max-w-3xl py-4 pb-8">
            {messages.length === 0 && !isRunning ? (
              <Empty className="border-0 py-12">
                <EmptyDescription>Send a message to start this conversation.</EmptyDescription>
              </Empty>
            ) : (
              messages.map((msg) => (
                <MessageRow
                  key={msg.id}
                  message={msg}
                  toolResultMap={toolResultMap}
                  isStickyUser={msg.id === lastUserMessageId}
                  turnDuration={turnDurationByMessageId.get(msg.id)}
                />
              ))
            )}

            {isRunning && (
              <MessageScrollerItem
                messageId={effectiveRunId ? `streaming-${effectiveRunId}` : "streaming"}
              >
                <Message align="start">
                  <MessageContent>
                    {stream.thinking && <ReasoningTrace text={stream.thinking} streaming />}
                    {liveUncommittedTools.map((tc) => (
                      <ToolCallTrace
                        key={tc.id}
                        name={tc.name}
                        args={tc.arguments}
                        output={tc.output}
                        status={tc.status}
                      />
                    ))}
                    {!stream.thinking && !stream.text && liveUncommittedTools.length === 0 && (
                      <Trace>
                        <TraceLine status="running">
                          <TraceIcon>
                            <BrainIcon weight="duotone" />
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
                    />
                  </MessageContent>
                </Message>
              </MessageScrollerItem>
            )}
          </MessageScrollerContent>
        </MessageScrollerViewport>
        <MessageScrollerButton
          direction="end"
          behavior="smooth"
          className="rounded-full shadow-md"
        />
      </MessageScroller>

      {/* Durable queue (issue #17) */}
      {queuedMessages.length > 0 && (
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
                  onClick={() =>
                    api.reorderQueuedMessage(sessionId, q.id, idx - 1).then(() =>
                      queryClient.invalidateQueries({
                        queryKey: ["session-queue", sessionId],
                      }),
                    )
                  }
                >
                  ↑
                </button>
                <button
                  type="button"
                  className="rounded-full px-1 hover:bg-background/60 disabled:opacity-30"
                  aria-label="Move down"
                  disabled={idx === queuedMessages.length - 1}
                  onClick={() =>
                    api.reorderQueuedMessage(sessionId, q.id, idx + 1).then(() =>
                      queryClient.invalidateQueries({
                        queryKey: ["session-queue", sessionId],
                      }),
                    )
                  }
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
      )}

      {/* Error + Composer */}
      <PromptComposer
        value={draft}
        onChange={setDraft}
        onSubmit={submit}
        onQueue={queueIt}
        onStop={effectiveRunId ? () => cancelMutation.mutate(effectiveRunId) : undefined}
        isRunning={isRunning}
        isSubmitting={sendMutation.isPending}
        isSteering={steering}
        error={displayError}
        provider={defaultProvider}
        selectedModel={session.model_override ?? defaultModel}
        defaultModel={defaultModel}
        onSelectModel={(next) => updateModelMutation.mutate(next)}
      />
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
