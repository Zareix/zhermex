import { useEffect, useRef, useState } from "react"

import { useMessageScroller } from "@/components/ui/message-scroller"
import { type MessageRecord } from "@/lib/api"
import { cn } from "@/lib/utils"

function relativeTime(iso: string): string {
  const diff = Date.now() - new Date(iso).getTime()
  const mins = Math.floor(diff / 60_000)
  if (mins < 1) return "now"
  if (mins < 60) return `${mins}m`
  const hours = Math.floor(mins / 60)
  if (hours < 24) return `${hours}h`
  const days = Math.floor(hours / 24)
  return `${days}d`
}

/**
 * Vertical rail listing user prompts, T3-Code style: one compact clickable
 * marker per user message, shown only where there is spare width (xl+).
 */
export function UserMessageRail({ messages }: { messages: MessageRecord[] }) {
  const { scrollToMessage } = useMessageScroller()
  const [currentId, setCurrentId] = useState<string | null>(null)
  const rootRef = useRef<HTMLElement | null>(null)

  const userMessages = messages.filter(
    (m) => m.role === "user" && m.parts.some((p) => p.type === "text" && p.text.trim()),
  )

  // "Current" = the last user message whose anchor has crossed the viewport top.
  useEffect(() => {
    const viewport = rootRef.current
      ?.closest('[data-slot="message-scroller"]')
      ?.querySelector<HTMLElement>('[data-slot="message-scroller-viewport"]')
    if (!viewport) return
    const update = () => {
      if (userMessages.length === 0) return
      const top = viewport.getBoundingClientRect().top + 80
      let current: string | null = null
      for (const item of viewport.querySelectorAll<HTMLElement>("[data-scroll-anchor='true']")) {
        const id = item.dataset.messageId
        if (!id || !userMessages.some((m) => m.id === id)) continue
        if (item.getBoundingClientRect().top <= top) current = id
        else break
      }
      setCurrentId(current ?? userMessages[0].id)
    }
    update()
    const observer = new ResizeObserver(update)
    viewport.addEventListener("scroll", update, { passive: true })
    observer.observe(viewport)
    return () => {
      viewport.removeEventListener("scroll", update)
      observer.disconnect()
    }
  }, [userMessages])

  if (userMessages.length === 0) return null

  return (
    <nav
      ref={rootRef}
      aria-label="User messages"
      className="absolute end-2 top-4 bottom-4 z-20 hidden w-40 flex-col justify-center gap-0.5 xl:flex"
    >
      {userMessages.map((msg) => {
        const text = msg.parts
          .filter((p) => p.type === "text")
          .map((p) => p.text)
          .join("\n")
        const isCurrent = msg.id === currentId
        return (
          <button
            key={msg.id}
            type="button"
            onClick={() => scrollToMessage(msg.id, { align: "start", behavior: "smooth" })}
            aria-current={isCurrent ? "true" : undefined}
            className={cn(
              "group/rail relative flex min-h-6 w-full cursor-pointer flex-col justify-center rounded-md px-2 py-1 text-start text-xs transition-colors",
              isCurrent
                ? "text-foreground before:absolute before:inset-y-1 before:start-0 before:w-0.5 before:rounded-full before:bg-primary"
                : "text-muted-foreground/70 hover:bg-muted/50 hover:text-muted-foreground",
            )}
          >
            <span className="truncate leading-4">{text.split("\n")[0] || "(empty)"}</span>
            <span className="text-[10px] opacity-70">{relativeTime(msg.created_at)}</span>
            {/* Full prompt on hover, without leaving the current position */}
            <span className="pointer-events-none absolute end-full top-0 me-2 hidden max-h-60 w-72 overflow-y-auto rounded-lg border border-border bg-popover p-2.5 text-xs whitespace-pre-wrap text-popover-foreground shadow-md group-hover/rail:block">
              {text}
            </span>
          </button>
        )
      })}
    </nav>
  )
}
