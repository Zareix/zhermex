import { CheckIcon, CopyIcon } from "@phosphor-icons/react"
import { memo, useEffect, useState } from "react"

import { EmbedUrlBlock } from "@/components/chat/EmbedUrlBlock"
import { MessageAttachments } from "@/components/chat/MessageAttachments"
import { MarkdownMessage } from "@/components/MarkdownMessage"
import { Bubble, BubbleContent } from "@/components/ui/bubble"
import { Button } from "@/components/ui/button"
import { Message, MessageContent, MessageFooter } from "@/components/ui/message"
import { MessageScrollerItem } from "@/components/ui/message-scroller"
import { type MessageRecord, type ProfileRecord } from "@/lib/api"
import { type LiveToolCall } from "@/lib/stream"

import { ReasoningTrace } from "./ReasoningTrace"
import { ToolCallGroupTrace, type ResolvedToolGroupStep } from "./ToolCallTrace"
import { type TurnDuration, TurnDurationFooter } from "./TurnTimers"

export const MessageRow = memo(function MessageRow({
  message,
  toolResultMap,
  liveToolsById,
  isStickyUser = false,
  omitToolCalls = false,
  omitThinking = false,
  turnDuration,
  turnProfile,
  turnPaused = true,
}: {
  message: MessageRecord
  toolResultMap: Map<string, { content: string; is_error: boolean }>
  liveToolsById?: Map<string, LiveToolCall>
  isStickyUser?: boolean
  omitToolCalls?: boolean
  omitThinking?: boolean
  turnDuration?: TurnDuration
  turnProfile?: Pick<ProfileRecord, "slug" | "avatar">
  turnPaused?: boolean
}) {
  // Sticky user messages are clamped to a few lines until clicked: no internal
  // scrollbar, no hard size limit, and the sticky header stays unobtrusive.
  const [expanded, setExpanded] = useState(false)

  if (message.role === "tool") {
    // Tool results are paired directly with their parent assistant ToolCall traces
    return null
  }

  const isUser = message.role === "user"
  const thinking = omitThinking
    ? ""
    : message.parts
        .filter((p) => p.type === "thinking")
        .map((p) => p.text)
        .join("\n")
  const text = message.parts
    .filter((p) => p.type === "text")
    .map((p) => p.text)
    .join("\n")
  const toolCalls = omitToolCalls ? [] : message.parts.filter((p) => p.type === "tool_call")
  const attachmentParts = message.parts.filter(
    (p): p is Extract<typeof p, { type: "attachment" | "image_url" }> =>
      p.type === "attachment" || p.type === "image_url",
  )
  const embedUrlParts = message.parts.filter(
    (p): p is Extract<typeof p, { type: "embed_url" }> => p.type === "embed_url",
  )

  if (isUser) {
    return (
      <MessageScrollerItem
        messageId={message.id}
        scrollAnchor
        className={
          isStickyUser
            ? "sticky top-0 z-10 -mx-4 bg-background/85 px-4 py-2 backdrop-blur-md md:-mx-6 md:px-6"
            : undefined
        }
      >
        <Message align="end">
          <MessageContent>
            {attachmentParts.length > 0 && (
              <div className="flex flex-col items-end gap-1.5">
                <MessageAttachments parts={attachmentParts} compact={isStickyUser && !expanded} />
              </div>
            )}
            {text && (
              <Bubble align="end" variant="default">
                <BubbleContent
                  className={
                    isStickyUser && !expanded
                      ? "line-clamp-3 whitespace-pre-wrap"
                      : "whitespace-pre-wrap"
                  }
                  onClick={isStickyUser ? () => setExpanded((e) => !e) : undefined}
                  aria-expanded={isStickyUser ? expanded : undefined}
                >
                  {text}
                </BubbleContent>
              </Bubble>
            )}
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
          {toolCalls.length > 0 && (
            <ToolCallGroupTrace
              steps={toolCalls.map<ResolvedToolGroupStep>((tc) => {
                const res = toolResultMap.get(tc.id)
                const live = res ? undefined : liveToolsById?.get(tc.id)
                return {
                  kind: "tool_call",
                  id: tc.id,
                  name: tc.name,
                  args: tc.arguments,
                  output: res ? res.content : live?.output,
                  status: res ? (res.is_error ? "error" : "done") : (live?.status ?? "running"),
                }
              })}
            />
          )}
          {text && (
            <Bubble variant="ghost">
              <BubbleContent className="w-full">
                <MarkdownMessage content={text} />
              </BubbleContent>
            </Bubble>
          )}
          {attachmentParts.length > 0 && (
            <div className="flex w-full min-w-0 flex-col items-start gap-2">
              <MessageAttachments parts={attachmentParts} variant="assistant" />
            </div>
          )}
          {embedUrlParts.length > 0 && (
            <div className="flex w-full min-w-0 flex-col items-start gap-2">
              {embedUrlParts.map((part, idx) => (
                <EmbedUrlBlock key={`${part.url}-${idx}`} url={part.url} />
              ))}
            </div>
          )}
          {(text || attachmentParts.length > 0 || embedUrlParts.length > 0 || turnDuration) && (
            <MessageFooter className="gap-1 tabular-nums">
              {turnDuration && (
                <TurnDurationFooter
                  duration={turnDuration}
                  profile={turnProfile}
                  paused={turnPaused}
                />
              )}
              {text && <CopyResponseAction text={text} />}
            </MessageFooter>
          )}
        </MessageContent>
      </Message>
    </MessageScrollerItem>
  )
})

/** Copy action for the AI reply: ghost icon button, swaps to a check for 2s. */
function CopyResponseAction({ text }: { text: string }) {
  const [copied, setCopied] = useState(false)
  useEffect(() => {
    if (!copied) return
    const timer = setTimeout(() => setCopied(false), 2000)
    return () => clearTimeout(timer)
  }, [copied])

  return (
    <Button
      variant="ghost"
      size="icon-xs"
      className="opacity-0 transition-opacity group-hover/message:opacity-100 focus-within:opacity-100"
      aria-label="Copier la réponse"
      title="Copier la réponse"
      onClick={() => {
        void navigator.clipboard.writeText(text)
        setCopied(true)
      }}
    >
      {copied ? (
        <CheckIcon className="size-3.5 text-primary" weight="bold" />
      ) : (
        <CopyIcon className="size-3.5" />
      )}
    </Button>
  )
}
