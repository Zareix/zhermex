import {
  BookOpenIcon,
  BrainIcon,
  ChatCircleTextIcon,
  ClockIcon,
  DesktopIcon,
  GearIcon,
  MoonIcon,
  PlusIcon,
  SignOutIcon,
  SunIcon,
  TrashIcon,
} from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import {
  Link,
  Outlet,
  createRootRoute,
  createRoute,
  createRouter,
  redirect,
  useNavigate,
  useRouterState,
} from "@tanstack/react-router"
import { useState } from "react"

import { AuthGate } from "@/components/AuthGate"
import { NewChatView, SessionChatView } from "@/components/ChatView"
import { CronsPage } from "@/components/CronsPage"
import { MemoryPage } from "@/components/MemoryPage"
import { ProfileSwitcher } from "@/components/ProfileSwitcher"
import { SessionSearchDialog } from "@/components/SessionSearchDialog"
import { isSettingsTab, SettingsPage } from "@/components/SettingsPage"
import { SkillsPage } from "@/components/SkillsPage"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Separator } from "@/components/ui/separator"
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarInset,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarMenuSkeleton,
  SidebarProvider,
  SidebarSeparator,
  SidebarTrigger,
  useSidebar,
} from "@/components/ui/sidebar"
import { api, setActiveProfileSlug } from "@/lib/api"
import { type ThemeMode, useTheme } from "@/lib/theme"

const configNavItems = [
  { to: "/memory" as const, label: "Memory & Soul", icon: BrainIcon },
  { to: "/skills" as const, label: "Skills", icon: BookOpenIcon },
  { to: "/crons" as const, label: "Crons", icon: ClockIcon },
  { to: "/settings" as const, label: "Settings", icon: GearIcon },
]

const RECENT_SESSIONS_LIMIT = 15
const SHOW_CRON_SESSIONS_KEY = "zhermex:show-cron-sessions"

function readShowCronSessions(): boolean {
  try {
    return localStorage.getItem(SHOW_CRON_SESSIONS_KEY) === "true"
  } catch {
    return false
  }
}

function ThemeIcon({ mode }: { mode: ThemeMode }) {
  if (mode === "light") return <SunIcon className="size-4" />
  if (mode === "dark") return <MoonIcon className="size-4" />
  return <DesktopIcon className="size-4" />
}

function themeLabel(mode: ThemeMode) {
  if (mode === "light") return "Theme: Light (click for Dark)"
  if (mode === "dark") return "Theme: Dark (click for System)"
  return "Theme: System (click for Light)"
}

function AppSidebar({
  username,
  profileSlug,
  version,
  onLogout,
}: {
  username: string
  profileSlug: string
  version?: string
  onLogout: () => void
}) {
  const navigate = useNavigate()
  const pathname = useRouterState({ select: (s) => s.location.pathname })
  const { setOpenMobile } = useSidebar()
  const { mode, cycleMode } = useTheme()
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
  const closeMobile = () => setOpenMobile(false)

  return (
    <Sidebar>
      <SidebarHeader className="shrink-0 overflow-hidden border-b border-sidebar-border px-3 py-2.5">
        <div className="flex min-w-0 items-center justify-between gap-2">
          <Link
            to="/"
            onClick={closeMobile}
            className="flex min-w-0 items-center gap-2 font-semibold tracking-tight"
          >
            <div className="flex size-7 shrink-0 items-center justify-center rounded-md bg-sidebar-primary text-sidebar-primary-foreground">
              <BrainIcon className="size-4.5" weight="duotone" />
            </div>
            <span className="truncate">Zhermex</span>
          </Link>
          {version && (
            <Badge variant="outline" className="shrink-0 font-mono text-[10px]">
              v{version}
            </Badge>
          )}
        </div>
      </SidebarHeader>

      <SidebarContent className="min-h-0 flex-1 overflow-hidden">
        {/* Chat & Scrollable Recent Sessions */}
        <SidebarGroup className="flex min-h-0 flex-1 flex-col overflow-hidden">
          <div className="mb-2 shrink-0 px-1">
            <Button
              variant="secondary"
              className="w-full justify-start gap-2"
              onClick={() => {
                closeMobile()
                navigate({ to: "/" })
              }}
            >
              <PlusIcon className="size-4" />
              <span>New chat</span>
            </Button>
          </div>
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
              <SessionSearchDialog onSelect={closeMobile} />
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
                            onClick={closeMobile}
                          />
                        }
                      >
                        {session.is_running ? (
                          <span className="size-2 shrink-0 animate-pulse rounded-full bg-primary" />
                        ) : session.source === "cron" ? (
                          <ClockIcon className="size-4 shrink-0 opacity-70" />
                        ) : (
                          <ChatCircleTextIcon className="size-4 shrink-0 opacity-70" />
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
        </SidebarGroup>

        <SidebarSeparator className="mx-0 shrink-0" />

        {/* Configuration */}
        <SidebarGroup className="shrink-0 overflow-hidden">
          <SidebarGroupLabel>Configuration</SidebarGroupLabel>
          <SidebarGroupContent>
            <SidebarMenu className="min-w-0">
              {configNavItems.map(({ to, label, icon: Icon }) => (
                <SidebarMenuItem key={to} className="min-w-0">
                  <SidebarMenuButton
                    isActive={pathname === to || pathname.startsWith(`${to}/`)}
                    className="w-full min-w-0 overflow-hidden"
                    render={<Link to={to} onClick={closeMobile} />}
                  >
                    <Icon className="size-4 shrink-0" />
                    <span className="truncate">{label}</span>
                  </SidebarMenuButton>
                </SidebarMenuItem>
              ))}
            </SidebarMenu>
          </SidebarGroupContent>
        </SidebarGroup>
      </SidebarContent>

      <SidebarFooter className="shrink-0 overflow-hidden border-t border-sidebar-border p-2 pb-[max(0.5rem,env(safe-area-inset-bottom))]">
        <div className="flex items-center justify-between gap-1 text-xs">
          <ProfileSwitcher
            username={username}
            activeProfileSlug={profileSlug}
            onSwitched={closeMobile}
          />
          <div className="flex shrink-0 items-center gap-0.5">
            <Button
              variant="ghost"
              size="icon-sm"
              title={themeLabel(mode)}
              aria-label={themeLabel(mode)}
              onClick={cycleMode}
            >
              <ThemeIcon mode={mode} />
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              title="Sign out"
              aria-label="Sign out"
              onClick={onLogout}
            >
              <SignOutIcon className="size-4" />
            </Button>
          </div>
        </div>
      </SidebarFooter>
    </Sidebar>
  )
}

function MobileHeader() {
  const navigate = useNavigate()
  return (
    <header className="flex h-12 shrink-0 items-center justify-between border-b border-border bg-background/95 px-3 backdrop-blur-sm md:hidden">
      <div className="flex items-center gap-2">
        <SidebarTrigger />
        <Separator orientation="vertical" className="h-4" />
        <Link to="/" className="flex items-center gap-2 text-sm font-semibold tracking-tight">
          <div className="flex size-6 items-center justify-center rounded-md bg-sidebar-primary text-sidebar-primary-foreground">
            <BrainIcon className="size-4" weight="duotone" />
          </div>
          <span>Zhermex</span>
        </Link>
      </div>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label="New chat"
        onClick={() => navigate({ to: "/" })}
      >
        <PlusIcon className="size-5" />
      </Button>
    </header>
  )
}

function AppShell() {
  const queryClient = useQueryClient()

  const authQuery = useQuery({
    queryKey: ["auth-status"],
    queryFn: api.authStatus,
    retry: false,
    // OfflineBanner passively observes this key: keep it fresh to detect a
    // server that goes down while the window stays open.
    refetchInterval: 15_000,
  })

  const healthQuery = useQuery({
    queryKey: ["health"],
    queryFn: api.health,
    refetchInterval: 30_000,
  })

  const logoutMutation = useMutation({
    mutationFn: api.logout,
    onSuccess: () => {
      setActiveProfileSlug(null)
      queryClient.clear()
      queryClient.invalidateQueries({ queryKey: ["auth-status"] })
      // Desktop shell: drop the keychain token and reopen onboarding.
      void window.zhermexDesktop?.logout()
    },
  })

  if (authQuery.isLoading) {
    return (
      <div className="flex min-h-dvh items-center justify-center text-sm text-muted-foreground">
        Connecting to Zhermex...
      </div>
    )
  }

  if (authQuery.isError) {
    // Server unreachable but we have cached state: keep the app usable offline.
    if (!authQuery.data) {
      return (
        <div className="flex min-h-dvh items-center justify-center p-4 text-center text-sm text-destructive">
          Unable to reach Zhermex API. Check that the daemon is running.
        </div>
      )
    }
  }

  if (!authQuery.data) {
    return (
      <div className="flex min-h-dvh items-center justify-center p-4 text-center text-sm text-destructive">
        Unable to reach Zhermex API. Check that the daemon is running.
      </div>
    )
  }

  if (authQuery.data.needs_setup || !authQuery.data.authenticated) {
    return <AuthGate needsSetup={authQuery.data.needs_setup} />
  }

  const { user, active_profile: activeProfile } = authQuery.data

  return (
    <SidebarProvider className="h-dvh overflow-hidden">
      <AppSidebar
        username={user?.username ?? ""}
        profileSlug={activeProfile?.slug ?? "default"}
        version={healthQuery.data?.version}
        onLogout={() => logoutMutation.mutate()}
      />
      <SidebarInset className="flex h-dvh min-h-0 flex-col overflow-hidden">
        <MobileHeader />
        <main className="flex min-h-0 flex-1 flex-col overflow-hidden">
          <Outlet />
        </main>
      </SidebarInset>
    </SidebarProvider>
  )
}

function SessionPage() {
  const { sessionId } = sessionRoute.useParams()
  return <SessionChatView key={sessionId} sessionId={sessionId} />
}

const rootRoute = createRootRoute({
  component: AppShell,
})

const indexRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/",
  component: NewChatView,
})

const sessionRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/sessions/$sessionId",
  component: SessionPage,
})

const memoryRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/memory",
  component: MemoryPage,
})

const skillsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/skills",
  component: SkillsPage,
})

const cronsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/crons",
  component: CronsPage,
})

function SettingsTabPage() {
  const { tab } = settingsTabRoute.useParams()
  return <SettingsPage tab={isSettingsTab(tab) ? tab : "profile"} />
}

const settingsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/settings",
  beforeLoad: () => {
    throw redirect({
      to: "/settings/$tab",
      params: { tab: "profile" },
      replace: true,
    })
  },
})

const settingsTabRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/settings/$tab",
  beforeLoad: ({ params }) => {
    if (!isSettingsTab(params.tab)) {
      throw redirect({
        to: "/settings/$tab",
        params: { tab: "profile" },
        replace: true,
      })
    }
  },
  component: SettingsTabPage,
})

const routeTree = rootRoute.addChildren([
  indexRoute,
  sessionRoute,
  memoryRoute,
  skillsRoute,
  cronsRoute,
  settingsRoute,
  settingsTabRoute,
])

export const router = createRouter({ routeTree })

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router
  }
}
