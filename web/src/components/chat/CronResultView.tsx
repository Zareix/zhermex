import {
  ArrowClockwiseIcon,
  ChatTextIcon,
  CheckIcon,
  ClockIcon,
  CopyIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react"
import { useEffect, useState } from "react"
import { ThinkingOrb } from "thinking-orbs"

import { EmbedUrlBlock } from "@/components/chat/EmbedUrlBlock"
import { MessageAttachments } from "@/components/chat/MessageAttachments"
import { type TurnDuration, LiveTurnTimer, TurnDurationFooter } from "@/components/chat/TurnTimers"
import { MarkdownMessage } from "@/components/MarkdownMessage"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Empty, EmptyDescription } from "@/components/ui/empty"
import type { MessageRecord, ProfileRecord, RunRecord, SessionRecord } from "@/lib/api"
import { cleanCronTitle, formatCronTimestamp } from "@/lib/cron-view"

interface CronResultViewProps {
  session: SessionRecord
  outputMessage: MessageRecord | null
  isRunning: boolean
  streamText: string
  runStartedAt: string | null
  failedRun: RunRecord | null | undefined
  turnDuration?: TurnDuration
  turnProfile?: Pick<ProfileRecord, "slug" | "avatar">
  onSwitchToThread: () => void
  onRetry?: () => void
  isRetrying?: boolean
}

/**
 * Fullscreen centered reader view for cron sessions: renders only the final
 * assistant output (Markdown, images, HTML embeds, files) without prompt/tool noise.
 */
export function CronResultView({
  session,
  outputMessage,
  isRunning,
  streamText,
  runStartedAt,
  failedRun,
  turnDuration,
  turnProfile,
  onSwitchToThread,
  onRetry,
  isRetrying = false,
}: CronResultViewProps) {
  const [copied, setCopied] = useState(false)

  useEffect(() => {
    if (!copied) return
    const timer = setTimeout(() => setCopied(false), 2000)
    return () => clearTimeout(timer)
  }, [copied])

  const title = cleanCronTitle(session.title)
  const timestamp = formatCronTimestamp(outputMessage?.created_at ?? session.updated_at)

  const text =
    outputMessage?.parts
      .filter((p) => p.type === "text")
      .map((p) => p.text)
      .join("\n")
      .trim() ?? ""

  const attachmentParts =
    outputMessage?.parts.filter(
      (p): p is Extract<typeof p, { type: "attachment" | "image_url" }> =>
        p.type === "attachment" || p.type === "image_url",
    ) ?? []

  const embedUrlParts =
    outputMessage?.parts.filter(
      (p): p is Extract<typeof p, { type: "embed_url" }> => p.type === "embed_url",
    ) ?? []

  // While a cron is streaming its final answer, prefer live text over stale output.
  const showLiveStreaming = isRunning && (!outputMessage || streamText.trim().length > 0)

  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-4 pb-[max(2.5rem,env(safe-area-inset-bottom))] md:px-6">
      <article className="mx-auto flex w-full max-w-3xl flex-col gap-6 py-6 md:py-10">
        <header className="space-y-2 border-b border-border/60 pb-5">
          <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
            <span className="inline-flex items-center gap-1.5 rounded-full bg-muted px-2.5 py-0.5 font-medium text-foreground/80">
              <ClockIcon className="size-3.5" weight="duotone" />
              Cron
            </span>
            {timestamp && (
              <time dateTime={outputMessage?.created_at ?? session.updated_at}>{timestamp}</time>
            )}
          </div>
          <h1 className="text-2xl font-semibold tracking-tight text-foreground md:text-3xl">
            {title}
          </h1>
        </header>

        {showLiveStreaming ? (
          <div className="space-y-4">
            {streamText.trim().length > 0 ? (
              <MarkdownMessage content={streamText} isStreaming />
            ) : (
              <div className="flex items-center gap-3 rounded-xl border border-border/60 bg-muted/30 px-4 py-5 text-sm text-muted-foreground">
                <ThinkingOrb state="composing" size={20} />
                <span>Cron is running…</span>
              </div>
            )}
            <LiveTurnTimer startedAt={runStartedAt} profile={turnProfile} />
          </div>
        ) : outputMessage ? (
          <div className="space-y-5">
            {text && <MarkdownMessage content={text} />}
            {attachmentParts.length > 0 && (
              <div className="flex w-full min-w-0 flex-col items-start gap-3">
                <MessageAttachments parts={attachmentParts} variant="assistant" />
              </div>
            )}
            {embedUrlParts.length > 0 && (
              <div className="flex w-full min-w-0 flex-col items-start gap-3">
                {embedUrlParts.map((part, idx) => (
                  <EmbedUrlBlock key={`${part.url}-${idx}`} url={part.url} tall />
                ))}
              </div>
            )}
          </div>
        ) : failedRun ? (
          <Alert variant="destructive">
            <WarningCircleIcon className="size-4" />
            <AlertTitle>Cron run failed</AlertTitle>
            <AlertDescription className="break-all">
              {failedRun.error ?? "Unknown error"}
            </AlertDescription>
            <div className="col-span-full mt-2 flex flex-wrap gap-2">
              {onRetry && (
                <Button
                  variant="outline"
                  size="sm"
                  className="h-7"
                  disabled={isRetrying}
                  onClick={onRetry}
                >
                  <ArrowClockwiseIcon weight="duotone" className="size-4" />
                  Retry
                </Button>
              )}
              <Button variant="outline" size="sm" className="h-7" onClick={onSwitchToThread}>
                <ChatTextIcon className="size-3.5" />
                Full thread
              </Button>
            </div>
          </Alert>
        ) : (
          <Empty className="border-0 py-10">
            <EmptyDescription>No output recorded for this cron run.</EmptyDescription>
            <Button variant="outline" size="sm" onClick={onSwitchToThread}>
              <ChatTextIcon className="size-3.5" />
              View full thread
            </Button>
          </Empty>
        )}

        {failedRun && outputMessage && (
          <Alert variant="destructive">
            <WarningCircleIcon className="size-4" />
            <AlertTitle>Cron run failed</AlertTitle>
            <AlertDescription className="break-all">
              {failedRun.error ?? "Unknown error"}
            </AlertDescription>
          </Alert>
        )}

        {(outputMessage || showLiveStreaming) && (
          <footer className="flex flex-wrap items-center justify-between gap-3 border-t border-border/50 pt-4 text-xs text-muted-foreground">
            <div className="flex items-center gap-2 tabular-nums">
              {turnDuration && !isRunning && (
                <TurnDurationFooter duration={turnDuration} profile={turnProfile} paused />
              )}
              {text && (
                <Button
                  variant="ghost"
                  size="xs"
                  className="gap-1.5 text-muted-foreground hover:text-foreground"
                  onClick={() => {
                    void navigator.clipboard.writeText(text)
                    setCopied(true)
                  }}
                >
                  {copied ? (
                    <>
                      <CheckIcon className="size-3.5 text-primary" weight="bold" />
                      <span>Copied</span>
                    </>
                  ) : (
                    <>
                      <CopyIcon className="size-3.5" />
                      <span>Copy</span>
                    </>
                  )}
                </Button>
              )}
            </div>
            <Button
              variant="ghost"
              size="xs"
              className="gap-1.5 text-muted-foreground hover:text-foreground"
              onClick={onSwitchToThread}
            >
              <ChatTextIcon className="size-3.5" />
              <span>Full thread</span>
            </Button>
          </footer>
        )}
      </article>
    </div>
  )
}
