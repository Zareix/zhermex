import {
  BookOpenIcon,
  BrainIcon,
  ChatCircleTextIcon,
  ClockIcon,
  DesktopIcon,
  GearIcon,
  ListIcon,
  MoonIcon,
  PlusIcon,
  SignOutIcon,
  SunIcon,
  TerminalIcon,
  XIcon,
} from "@phosphor-icons/react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Link,
  Outlet,
  createRootRoute,
  createRoute,
  createRouter,
  useNavigate,
} from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { AuthGate } from "@/components/AuthGate";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { api } from "@/lib/api";
import { type ThemeMode, useTheme } from "@/lib/theme";
import { cn } from "@/lib/utils";

const configNavItems = [
  { to: "/memory" as const, label: "Memory & Soul", icon: BrainIcon },
  { to: "/skills" as const, label: "Skills", icon: BookOpenIcon },
  { to: "/crons" as const, label: "Crons", icon: ClockIcon },
  { to: "/settings" as const, label: "Settings", icon: GearIcon },
];

const RECENT_SESSIONS_LIMIT = 15;

function ThemeIcon({ mode }: { mode: ThemeMode }) {
  if (mode === "light") return <SunIcon className="size-4" />;
  if (mode === "dark") return <MoonIcon className="size-4" />;
  return <DesktopIcon className="size-4" />;
}

function themeLabel(mode: ThemeMode) {
  if (mode === "light") return "Theme: Light (click for Dark)";
  if (mode === "dark") return "Theme: Dark (click for System)";
  return "Theme: System (click for Light)";
}

function AppShell() {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const { mode, cycleMode } = useTheme();
  const [mobileNavOpen, setMobileNavOpen] = useState(false);

  useEffect(() => {
    if (!mobileNavOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMobileNavOpen(false);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [mobileNavOpen]);

  const authQuery = useQuery({
    queryKey: ["auth-status"],
    queryFn: api.authStatus,
    retry: false,
  });

  const isAuthenticated = Boolean(authQuery.data?.authenticated && !authQuery.data?.needs_setup);

  const healthQuery = useQuery({
    queryKey: ["health"],
    queryFn: api.health,
    refetchInterval: 30_000,
  });

  const sessionsQuery = useQuery({
    queryKey: ["sessions", RECENT_SESSIONS_LIMIT],
    queryFn: () => api.listSessions(RECENT_SESSIONS_LIMIT),
    enabled: isAuthenticated,
  });

  const createSessionMutation = useMutation({
    mutationFn: () => api.createSession(),
    onSuccess: (session) => {
      queryClient.invalidateQueries({ queryKey: ["sessions"] });
      setMobileNavOpen(false);
      navigate({ to: "/sessions/$sessionId", params: { sessionId: session.id } });
    },
  });

  const logoutMutation = useMutation({
    mutationFn: api.logout,
    onSuccess: () => {
      setMobileNavOpen(false);
      queryClient.invalidateQueries({ queryKey: ["auth-status"] });
    },
  });

  if (authQuery.isLoading) {
    return (
      <div className="flex min-h-dvh items-center justify-center text-sm text-muted-foreground">
        Connecting to Zhermex...
      </div>
    );
  }

  if (authQuery.isError || !authQuery.data) {
    return (
      <div className="flex min-h-dvh items-center justify-center p-4 text-center text-sm text-destructive">
        Unable to reach Zhermex API. Check that the daemon is running.
      </div>
    );
  }

  if (authQuery.data.needs_setup || !authQuery.data.authenticated) {
    return <AuthGate needsSetup={authQuery.data.needs_setup} />;
  }

  const { user, active_profile: activeProfile } = authQuery.data;
  const sessions = sessionsQuery.data ?? [];
  const closeMobileNav = () => setMobileNavOpen(false);

  const sidebarContent = (
    <div className="flex h-full flex-col bg-sidebar text-sidebar-foreground">
      {/* Brand header */}
      <div className="flex h-14 shrink-0 items-center justify-between border-b border-sidebar-border px-4">
        <Link
          to="/"
          onClick={closeMobileNav}
          className="flex items-center gap-2 font-semibold tracking-tight"
        >
          <div className="flex size-7 items-center justify-center rounded-md bg-sidebar-primary text-sidebar-primary-foreground">
            <TerminalIcon className="size-4" weight="bold" />
          </div>
          <span>Zhermex</span>
        </Link>
        <div className="flex items-center gap-1.5">
          {healthQuery.data && (
            <Badge variant="outline" className="font-mono text-[10px]">
              v{healthQuery.data.version}
            </Badge>
          )}
          <Button
            variant="ghost"
            size="icon-sm"
            className="md:hidden"
            aria-label="Close navigation"
            onClick={closeMobileNav}
          >
            <XIcon className="size-4" />
          </Button>
        </div>
      </div>

      {/* Chat & Recent Sessions section */}
      <div className="flex min-h-0 flex-1 flex-col p-2">
        <Button
          variant="secondary"
          className="mb-3 w-full justify-start gap-2"
          disabled={createSessionMutation.isPending}
          onClick={() => createSessionMutation.mutate()}
        >
          <PlusIcon className="size-4" />
          <span>New chat</span>
        </Button>

        <div className="mb-1.5 flex items-center justify-between px-2">
          <span className="text-[11px] font-medium uppercase tracking-wider text-muted-foreground">
            Recent sessions
          </span>
        </div>

        <div className="flex-1 space-y-0.5 overflow-y-auto pr-0.5">
          {sessions.length === 0 ? (
            <p className="px-2 py-3 text-xs text-muted-foreground">No sessions yet.</p>
          ) : (
            sessions.map((session) => (
              <Link
                key={session.id}
                to="/sessions/$sessionId"
                params={{ sessionId: session.id }}
                onClick={closeMobileNav}
                activeProps={{
                  className: "bg-sidebar-accent text-sidebar-accent-foreground",
                }}
                inactiveProps={{
                  className:
                    "text-muted-foreground hover:bg-sidebar-accent/50 hover:text-sidebar-foreground",
                }}
                className="flex items-center gap-2 rounded-md px-2.5 py-2 text-sm transition-colors md:py-1.5"
              >
                <ChatCircleTextIcon className="size-3.5 shrink-0 opacity-70" />
                <span className="truncate">{session.title}</span>
              </Link>
            ))
          )}
        </div>
      </div>

      {/* Configuration section */}
      <div className="shrink-0 border-t border-sidebar-border p-2">
        <div className="mb-1 px-2 pt-1">
          <span className="text-[11px] font-medium uppercase tracking-wider text-muted-foreground">
            Configuration
          </span>
        </div>
        <nav className="space-y-0.5">
          {configNavItems.map(({ to, label, icon: Icon }) => (
            <Link
              key={to}
              to={to}
              onClick={closeMobileNav}
              activeProps={{ className: "bg-sidebar-accent text-sidebar-accent-foreground" }}
              inactiveProps={{
                className:
                  "text-muted-foreground hover:bg-sidebar-accent/50 hover:text-sidebar-foreground",
              }}
              className="flex items-center gap-2.5 rounded-md px-2.5 py-2 text-sm font-medium transition-colors md:py-1.5"
            >
              <Icon className="size-4" />
              <span>{label}</span>
            </Link>
          ))}
        </nav>
      </div>

      {/* Footer: profile, theme (system/light/dark), logout */}
      <div className="shrink-0 border-t border-sidebar-border p-3 pb-[max(0.75rem,env(safe-area-inset-bottom))]">
        <div className="flex items-center justify-between gap-2 text-xs">
          <div className="min-w-0">
            <p className="truncate font-medium text-sidebar-foreground">{user?.username}</p>
            <p className="truncate text-muted-foreground">
              profile: <span className="font-mono">{activeProfile?.slug ?? "default"}</span>
            </p>
          </div>
          <div className="flex items-center gap-1">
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
              onClick={() => logoutMutation.mutate()}
            >
              <SignOutIcon className="size-4" />
            </Button>
          </div>
        </div>
      </div>
    </div>
  );

  return (
    <div className="flex h-dvh flex-col overflow-hidden bg-background text-foreground md:flex-row">
      {/* Mobile top bar */}
      <header className="flex h-13 shrink-0 items-center justify-between border-b border-border bg-sidebar/90 px-3 backdrop-blur-sm md:hidden">
        <div className="flex items-center gap-2">
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Open navigation"
            onClick={() => setMobileNavOpen(true)}
          >
            <ListIcon className="size-5" />
          </Button>
          <Link to="/" className="flex items-center gap-2 text-sm font-semibold tracking-tight">
            <div className="flex size-6 items-center justify-center rounded-md bg-sidebar-primary text-sidebar-primary-foreground">
              <TerminalIcon className="size-3.5" weight="bold" />
            </div>
            <span>Zhermex</span>
          </Link>
        </div>

        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="New chat"
          disabled={createSessionMutation.isPending}
          onClick={() => createSessionMutation.mutate()}
        >
          <PlusIcon className="size-5" />
        </Button>
      </header>

      {/* Desktop static sidebar */}
      <aside className="hidden w-64 shrink-0 border-r border-sidebar-border md:block">
        {sidebarContent}
      </aside>

      {/* Mobile slide-over drawer */}
      <div
        className={cn(
          "fixed inset-0 z-50 md:hidden",
          mobileNavOpen ? "pointer-events-auto" : "pointer-events-none",
        )}
        aria-hidden={!mobileNavOpen}
      >
        <div
          onClick={closeMobileNav}
          className={cn(
            "absolute inset-0 bg-black/50 backdrop-blur-[1px] transition-opacity duration-200",
            mobileNavOpen ? "opacity-100" : "opacity-0",
          )}
        />
        <aside
          className={cn(
            "relative h-full w-72 max-w-[85vw] border-r border-sidebar-border shadow-xl transition-transform duration-200 ease-out",
            mobileNavOpen ? "translate-x-0" : "-translate-x-full",
          )}
        >
          {sidebarContent}
        </aside>
      </div>

      {/* Main content area */}
      <main className="min-h-0 flex-1 overflow-y-auto p-4 pb-[max(1rem,env(safe-area-inset-bottom))] md:p-6">
        <Outlet />
      </main>
    </div>
  );
}

function PlaceholderPage({
  title,
  phase,
  description,
}: {
  title: string;
  phase: string;
  description: string;
}) {
  return (
    <div className="mx-auto max-w-3xl space-y-4">
      <div className="flex flex-wrap items-center gap-2.5">
        <h1 className="text-lg font-semibold tracking-tight md:text-xl">{title}</h1>
        <Badge>{phase}</Badge>
      </div>
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Ready for implementation</CardTitle>
          <CardDescription>{description}</CardDescription>
        </CardHeader>
        <CardContent className="text-xs text-muted-foreground">
          Phase 0 foundation is active: authentication, SQLite WAL + FTS5 storage, profile
          isolation, OpenAPI schema, and embedded Bun/React delivery are live.
        </CardContent>
      </Card>
    </div>
  );
}

function SessionPlaceholderPage() {
  const { sessionId } = sessionRoute.useParams();
  return (
    <PlaceholderPage
      title="Chat Session"
      phase="Phase 1"
      description={`Active session ${sessionId} — real-time resumable streaming chat with detached Tokio runs lands in Phase 1.`}
    />
  );
}

const rootRoute = createRootRoute({
  component: AppShell,
});

const indexRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/",
  component: () => (
    <PlaceholderPage
      title="Chat"
      phase="Phase 1"
      description="Start a new conversation or pick a recent session from the sidebar. Streaming agent loop lands in Phase 1."
    />
  ),
});

const sessionRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/sessions/$sessionId",
  component: SessionPlaceholderPage,
});

const memoryRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/memory",
  component: () => (
    <PlaceholderPage
      title="Memory & Soul"
      phase="Phase 2"
      description="Inspect and edit MEMORY.md, USER.md, and SOUL.md with context size budgets."
    />
  ),
});

const skillsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/skills",
  component: () => (
    <PlaceholderPage
      title="Skills"
      phase="Phase 2"
      description="Browse, create, and edit agentskills.io-compatible skills learned by the agent."
    />
  ),
});

const cronsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/crons",
  component: () => (
    <PlaceholderPage
      title="Crons"
      phase="Phase 3"
      description="Manage scheduled prompt and script jobs with preflight checks, run logs, and Bark webhooks."
    />
  ),
});

const settingsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/settings",
  component: () => (
    <PlaceholderPage
      title="Settings & MCP"
      phase="Phase 2 / 3"
      description="Edit YAML configuration with schema validation, reload MCP servers (donsetch, bladebro), and manage API tokens for iOS."
    />
  ),
});

const routeTree = rootRoute.addChildren([
  indexRoute,
  sessionRoute,
  memoryRoute,
  skillsRoute,
  cronsRoute,
  settingsRoute,
]);

export const router = createRouter({ routeTree });

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
