import { memo, useEffect, useMemo, useRef, useState } from "react"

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
function UserMessageRailInner({ messages }: { messages: MessageRecord[] }) {
  const { scrollToMessage } = useMessageScroller()
  const [currentId, setCurrentId] = useState<string | null>(null)
  const [isVisible, setIsVisible] = useState(() =>
    typeof window !== "undefined" ? window.matchMedia("(min-width: 1280px)").matches : false,
  )
  const rootRef = useRef<HTMLElement | null>(null)

  // Only track scroll when the rail is actually shown (`xl:flex`, >= 1280px).
  useEffect(() => {
    const mql = window.matchMedia("(min-width: 1280px)")
    const onChange = (e: MediaQueryListEvent) => setIsVisible(e.matches)
    setIsVisible(mql.matches)
    mql.addEventListener("change", onChange)
    return () => mql.removeEventListener("change", onChange)
  }, [])

  // Stable identity per message list: the observer below must not tear down and
  // re-measure on every streamed token.
  const userMessages = useMemo(
    () =>
      messages.filter(
        (m) => m.role === "user" && m.parts.some((p) => p.type === "text" && p.text.trim()),
      ),
    [messages],
  )

  // "Current" = the last user message whose anchor has crossed the viewport top.
  useEffect(() => {
    if (!isVisible) return
    const viewport = rootRef.current
      ?.closest('[data-slot="message-scroller"]')
      ?.querySelector<HTMLElement>('[data-slot="message-scroller-viewport"]')
    if (!viewport) return
    let rafId = 0
    const update = () => {
      rafId = 0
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
    const scheduleUpdate = () => {
      if (rafId === 0) {
        rafId = window.requestAnimationFrame(update)
      }
    }
    update()
    const observer = new ResizeObserver(scheduleUpdate)
    viewport.addEventListener("scroll", scheduleUpdate, { passive: true })
    observer.observe(viewport)
    return () => {
      if (rafId !== 0) window.cancelAnimationFrame(rafId)
      viewport.removeEventListener("scroll", scheduleUpdate)
      observer.disconnect()
    }
  }, [userMessages, isVisible])

  if (!isVisible || userMessages.length === 0) return null

  return (
    <nav
      ref={rootRef}
      aria-label="User messages"
      className="absolute start-2 top-4 bottom-4 z-20 hidden flex-col justify-center gap-0.5 xl:flex"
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
            aria-label={`Aller au message : ${text.split("\n")[0]}`}
            className="group/rail relative flex min-h-3 cursor-pointer items-center px-1"
          >
            {/* Horizontal bar marker only; the full prompt lives in the hover popover */}
            <span
              className={cn(
                "h-0.5 rounded-full transition-all",
                isCurrent
                  ? "w-7 bg-primary"
                  : "w-4 bg-muted-foreground/40 group-hover/rail:bg-muted-foreground",
              )}
            />
            {/* Prompt on hover, single line with ellipsis */}
            <span className="pointer-events-none absolute start-full top-1/2 ms-2 hidden max-w-72 -translate-y-1/2 items-center gap-2 rounded-lg border border-border bg-popover px-2.5 py-1.5 text-left text-xs shadow-md group-hover/rail:flex">
              <span className="truncate text-popover-foreground">{text.split("\n")[0]}</span>
              <span className="shrink-0 text-[10px] text-muted-foreground">
                {relativeTime(msg.created_at)}
              </span>
            </span>
          </button>
        )
      })}
    </nav>
  )
}

export const UserMessageRail = memo(UserMessageRailInner)
