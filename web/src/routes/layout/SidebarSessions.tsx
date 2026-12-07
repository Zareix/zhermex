import { ClockIcon, TrashIcon } from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate, useRouterState } from "@tanstack/react-router"
import { useEffect, useState } from "react"

import { ProfileBotAvatar } from "@/components/ProfileBotAvatar"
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
import {
  api,
  type RunActivity,
  type SessionListItem,
  getActiveProfileSlug,
  setActiveProfileSlug,
} from "@/lib/api"

const RECENT_SESSIONS_LIMIT = 15
const SHOW_CRON_SESSIONS_KEY = "zhermex:show-cron-sessions"
// Emitted by SessionChatView after it marks a thread as read (same tab).
const LAST_OPEN_EVENT = "zhermex:last-open"
const LAST_OPEN_PREFIX = "zhermex:last-open:"
// Les bots des vieux threads (24 h sans activité) restent figés, vus ou non.
const STALE_SESSION_MS = 24 * 60 * 60 * 1000

function readShowCronSessions(): boolean {
  try {
    return localStorage.getItem(SHOW_CRON_SESSIONS_KEY) === "true"
  } catch {
    return false
  }
}

/** Session id → last-open epoch ms, read once per storage change instead of per render. */
function readLastOpenMap(): Record<string, number> {
  const map: Record<string, number> = {}
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const key = localStorage.key(i)
      if (!key?.startsWith(LAST_OPEN_PREFIX)) continue
      map[key.slice(LAST_OPEN_PREFIX.length)] = Date.parse(localStorage.getItem(key) ?? "")
    }
  } catch {
    // ignore storage errors
  }
  return map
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
  // All profiles: the sidebar lists every session, differentiated by the
  // owning profile's bot avatar.
  const profilesQuery = useQuery({
    queryKey: ["profiles"],
    queryFn: api.listProfiles,
    staleTime: 60_000,
  })
  const sessionsQuery = useQuery({
    queryKey: ["sessions", RECENT_SESSIONS_LIMIT, showCronSessions],
    queryFn: () => api.listSessions(RECENT_SESSIONS_LIMIT, showCronSessions, true),
  })

  const [lastOpenMap, setLastOpenMap] = useState<Record<string, number>>(readLastOpenMap)
  useEffect(() => {
    const refresh = () => setLastOpenMap(readLastOpenMap())
    refresh()
    window.addEventListener("storage", refresh)
    window.addEventListener(LAST_OPEN_EVENT, refresh)
    return () => {
      window.removeEventListener("storage", refresh)
      window.removeEventListener(LAST_OPEN_EVENT, refresh)
    }
  }, [pathname, sessionsQuery.dataUpdatedAt])

  // Live run-activity updates over SSE; no polling. The server sends an
  // initial snapshot on connect, so the sidebar converges immediately.
  useEffect(() => {
    const source = new EventSource("/api/v1/events")
    const apply = (e: MessageEvent) => {
      const a = JSON.parse(e.data) as {
        session_id: string
        is_running: boolean
        activity: RunActivity | null
      }
      queryClient.setQueriesData<SessionListItem[]>({ queryKey: ["sessions"] }, (items) =>
        items?.map((s) =>
          s.id === a.session_id
            ? {
                ...s,
                is_running: a.is_running,
                activity: a.is_running ? a.activity : null,
              }
            : s,
        ),
      )
    }
    source.addEventListener("activity", apply)
    return () => source.close()
  }, [queryClient])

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
  const profileBySlug = new Map(
    (profilesQuery.data ?? []).map((profile) => [profile.slug, profile]),
  )

  /** Open a session: activate its owning profile first if it differs. */
  const openSession = (session: SessionListItem) => {
    const slug = session.profile_slug
    if (slug && slug !== getActiveProfileSlug()) {
      setActiveProfileSlug(slug)
      void queryClient.invalidateQueries()
    }
  }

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
              // Seen = the user opened the thread since its last response;
              // unseen threads keep their profile bot moving to draw the eye.
              const openedAt = lastOpenMap[session.id] ?? Number.NaN
              const seen = !Number.isNaN(openedAt) && openedAt >= Date.parse(session.updated_at)
              const stale = Date.now() - Date.parse(session.updated_at) > STALE_SESSION_MS
              const frozen = seen || stale
              return (
                <SidebarMenuItem key={session.id} className="group/session min-w-0">
                  <SidebarMenuButton
                    isActive={isActive}
                    className="w-full min-w-0 overflow-hidden pr-7"
                    render={
                      <Link
                        to="/sessions/$sessionId"
                        params={{ sessionId: session.id }}
                        onClick={() => {
                          openSession(session)
                          onSelect()
                        }}
                      />
                    }
                  >
                    {session.is_running ? (
                      <ProfileBotAvatar
                        profile={{
                          slug: session.profile_slug ?? "",
                          avatar: profileBySlug.get(session.profile_slug ?? "")?.avatar,
                        }}
                        size={20}
                        state="working"
                        title="Thread en cours d'exécution"
                        aria-label={`En cours · profil ${session.profile_slug ?? ""}`}
                      />
                    ) : session.source === "cron" ? (
                      <ProfileBotAvatar
                        profile={{
                          slug: session.profile_slug ?? "",
                          avatar: profileBySlug.get(session.profile_slug ?? "")?.avatar,
                        }}
                        size={20}
                        state="sleeping"
                        paused={frozen}
                        className="rounded-full border-muted-foreground/60 ring-1"
                        aria-label={`Session cron · profil ${session.profile_slug ?? ""}`}
                      />
                    ) : (
                      <ProfileBotAvatar
                        profile={{
                          slug: session.profile_slug ?? "",
                          avatar: profileBySlug.get(session.profile_slug ?? "")?.avatar,
                        }}
                        size={20}
                        paused={frozen}
                        title={`Profil ${session.profile_slug ?? ""}`}
                      />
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
                    className={`absolute top-1/2 right-1 flex size-6 -translate-y-1/2 items-center justify-center rounded-md text-muted-foreground transition-opacity hover:bg-sidebar-accent hover:text-destructive ${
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
