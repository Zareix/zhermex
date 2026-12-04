import { memo, useState } from "react"

import { MarkdownMessage } from "@/components/MarkdownMessage"
import { Bubble, BubbleContent } from "@/components/ui/bubble"
import { Message, MessageContent } from "@/components/ui/message"
import { MessageScrollerItem } from "@/components/ui/message-scroller"
import { type MessageRecord } from "@/lib/api"

import { ReasoningTrace } from "./ReasoningTrace"
import { ToolCallTrace } from "./ToolCallTrace"
import { type TurnDuration, TurnDurationFooter } from "./TurnTimers"

export const MessageRow = memo(function MessageRow({
  message,
  toolResultMap,
  isStickyUser = false,
  turnDuration,
  animateTools = false,
}: {
  message: MessageRecord
  toolResultMap: Map<string, { content: string; is_error: boolean }>
  isStickyUser?: boolean
  turnDuration?: TurnDuration
  /** True when this message just replaced the live streaming block: animate tool icons. */
  animateTools?: boolean
}) {
  // Sticky user messages are clamped to a few lines until clicked: no internal
  // scrollbar, no hard size limit, and the sticky header stays unobtrusive.
  const [expanded, setExpanded] = useState(false)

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
                animate={animateTools}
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
})
