import { ClockIcon, TrashIcon } from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate, useRouterState } from "@tanstack/react-router"
import { Orb } from "@yogesharc/thinking-orbs"
import { useState } from "react"

import { SessionSearchDialog } from "@/components/SessionSearchDialog"
import { Button } from "@/components/ui/button"
import {
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarMenuSkeleton,
} from "@/components/ui/sidebar"
import { api } from "@/lib/api"

const RECENT_SESSIONS_LIMIT = 15
const SHOW_CRON_SESSIONS_KEY = "zhermex:show-cron-sessions"

/** Server-side run activity -> thinking-orbs state. */
const ACTIVITY_ORB_STATE = {
  thinking: "reasoning",
  searching: "searching",
  working: "working",
  responding: "working",
  compacting: "compacting",
} as const

function readShowCronSessions(): boolean {
  try {
    return localStorage.getItem(SHOW_CRON_SESSIONS_KEY) === "true"
  } catch {
    return false
  }
}

/** "Recent sessions" list: cron-toggle + search + scrollable sessions with delete. */
export function SidebarSessions({ onSelect }: { onSelect: () => void }) {
  const navigate = useNavigate()
  const pathname = useRouterState({ select: (s) => s.location.pathname })
  const [showCronSessions, setShowCronSessions] = useState<boolean>(readShowCronSessions)

  const toggleShowCronSessions = () => {
    setShowCronSessions((prev) => {
      const next = !prev
      try {
        localStorage.setItem(SHOW_CRON_SESSIONS_KEY, String(next))
      } catch {
        // ignore storage errors
      }
      return next
    })
  }

  const queryClient = useQueryClient()
  const sessionsQuery = useQuery({
    queryKey: ["sessions", RECENT_SESSIONS_LIMIT, showCronSessions],
    queryFn: () => api.listSessions(RECENT_SESSIONS_LIMIT, showCronSessions),
    refetchInterval: 10_000,
  })

  const deleteSessionMutation = useMutation({
    mutationFn: (sessionId: string) => api.deleteSession(sessionId),
    onSuccess: (_data, deletedId) => {
      queryClient.invalidateQueries({ queryKey: ["sessions"] })
      if (pathname === `/sessions/${deletedId}`) {
        navigate({ to: "/" })
      }
    },
  })

  const sessions = sessionsQuery.data ?? []

  return (
    <>
      <div className="flex shrink-0 items-center justify-between pr-1">
        <SidebarGroupLabel>Recent sessions</SidebarGroupLabel>
        <div className="flex items-center gap-0.5">
          <Button
            type="button"
            variant={showCronSessions ? "secondary" : "ghost"}
            size="icon-xs"
            aria-pressed={showCronSessions}
            aria-label={showCronSessions ? "Hide cron sessions" : "Show cron sessions"}
            title={
              showCronSessions
                ? "Showing cron sessions (click to hide)"
                : "Cron sessions hidden (click to show)"
            }
            onClick={toggleShowCronSessions}
          >
            <ClockIcon
              className={`size-3.5 ${showCronSessions ? "text-foreground" : "text-muted-foreground opacity-60"}`}
            />
          </Button>
          <SessionSearchDialog onSelect={onSelect} />
        </div>
      </div>
      <SidebarGroupContent className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-contain">
        <SidebarMenu className="min-w-0">
          {sessionsQuery.isLoading ? (
            <>
              <SidebarMenuSkeleton showIcon />
              <SidebarMenuSkeleton showIcon />
            </>
          ) : sessions.length === 0 ? (
            <p className="px-2 py-2 text-xs text-muted-foreground">No sessions yet.</p>
          ) : (
            sessions.map((session) => {
              const target = `/sessions/${session.id}`
              const isActive = pathname === target
              return (
                <SidebarMenuItem key={session.id} className="group/session min-w-0">
                  <SidebarMenuButton
                    isActive={isActive}
                    className="w-full min-w-0 overflow-hidden pr-7"
                    render={
                      <Link
                        to="/sessions/$sessionId"
                        params={{ sessionId: session.id }}
                        onClick={onSelect}
                      />
                    }
                  >
                    {session.is_running ? (
                      <Orb
                        size={12}
                        state={ACTIVITY_ORB_STATE[session.activity ?? "working"]}
                        label="Thread en cours d'exécution"
                        className="shrink-0 text-primary"
                      />
                    ) : session.source === "cron" ? (
                      <span
                        title="Session cron"
                        className="size-1 shrink-0 rounded-full border border-muted-foreground/60"
                      />
                    ) : (
                      <span className="size-1 shrink-0 rounded-full bg-muted-foreground/40" />
                    )}
                    <span className="min-w-0 flex-1 truncate">{session.title}</span>
                  </SidebarMenuButton>
                  <button
                    type="button"
                    aria-label={`Delete ${session.title}`}
                    title="Delete session"
                    disabled={deleteSessionMutation.isPending}
                    onClick={(e) => {
                      e.preventDefault()
                      e.stopPropagation()
                      if (!window.confirm(`Supprimer la session « ${session.title} » ?`)) return
                      deleteSessionMutation.mutate(session.id)
                    }}
                    className={`absolute top-1/2 right-1 flex size-6 -translate-y-1/2 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-opacity hover:bg-sidebar-accent hover:text-destructive ${
                      isActive
                        ? "opacity-75 hover:opacity-100"
                        : "opacity-0 group-focus-within/session:opacity-100 group-hover/session:opacity-100"
                    }`}
                  >
                    <TrashIcon className="size-3.5" />
                  </button>
                </SidebarMenuItem>
              )
            })
          )}
        </SidebarMenu>
      </SidebarGroupContent>
    </>
  )
}
