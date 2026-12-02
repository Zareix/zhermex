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
} from "@phosphor-icons/react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Link,
  Outlet,
  createRootRoute,
  createRoute,
  createRouter,
  useNavigate,
  useRouterState,
} from "@tanstack/react-router";
import { AuthGate } from "@/components/AuthGate";
import { NewChatView, SessionChatView } from "@/components/ChatView";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Separator } from "@/components/ui/separator";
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
} from "@/components/ui/sidebar";
import { api } from "@/lib/api";
import { type ThemeMode, useTheme } from "@/lib/theme";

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

function AppSidebar({
  username,
  profileSlug,
  version,
  onLogout,
}: {
  username: string;
  profileSlug: string;
  version?: string;
  onLogout: () => void;
}) {
  const navigate = useNavigate();
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const { setOpenMobile } = useSidebar();
  const { mode, cycleMode } = useTheme();

  const sessionsQuery = useQuery({
    queryKey: ["sessions", RECENT_SESSIONS_LIMIT],
    queryFn: () => api.listSessions(RECENT_SESSIONS_LIMIT),
    refetchInterval: 10_000,
  });

  const sessions = sessionsQuery.data ?? [];
  const closeMobile = () => setOpenMobile(false);

  return (
    <Sidebar>
      <SidebarHeader className="border-b border-sidebar-border px-3 py-2.5">
        <div className="flex items-center justify-between gap-2">
          <Link
            to="/"
            onClick={closeMobile}
            className="flex items-center gap-2 font-semibold tracking-tight"
          >
            <div className="flex size-7 items-center justify-center rounded-md bg-sidebar-primary text-sidebar-primary-foreground">
              <BrainIcon className="size-4.5" weight="duotone" />
            </div>
            <span>Zhermex</span>
          </Link>
          {version && (
            <Badge variant="outline" className="font-mono text-[10px]">
              v{version}
            </Badge>
          )}
        </div>
      </SidebarHeader>

      <SidebarContent>
        {/* Chat & Recent Sessions */}
        <SidebarGroup className="flex-1">
          <div className="mb-2 px-1">
            <Button
              variant="secondary"
              className="w-full justify-start gap-2"
              onClick={() => {
                closeMobile();
                navigate({ to: "/" });
              }}
            >
              <PlusIcon className="size-4" />
              <span>New chat</span>
            </Button>
          </div>
          <SidebarGroupLabel>Recent sessions</SidebarGroupLabel>
          <SidebarGroupContent>
            <SidebarMenu>
              {sessionsQuery.isLoading ? (
                <>
                  <SidebarMenuSkeleton showIcon />
                  <SidebarMenuSkeleton showIcon />
                </>
              ) : sessions.length === 0 ? (
                <p className="px-2 py-2 text-xs text-muted-foreground">No sessions yet.</p>
              ) : (
                sessions.map((session) => {
                  const target = `/sessions/${session.id}`;
                  return (
                    <SidebarMenuItem key={session.id}>
                      <SidebarMenuButton
                        isActive={pathname === target}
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
                        ) : (
                          <ChatCircleTextIcon className="size-4 shrink-0 opacity-70" />
                        )}
                        <span className="truncate">{session.title}</span>
                      </SidebarMenuButton>
                    </SidebarMenuItem>
                  );
                })
              )}
            </SidebarMenu>
          </SidebarGroupContent>
        </SidebarGroup>

        <SidebarSeparator />

        {/* Configuration */}
        <SidebarGroup>
          <SidebarGroupLabel>Configuration</SidebarGroupLabel>
          <SidebarGroupContent>
            <SidebarMenu>
              {configNavItems.map(({ to, label, icon: Icon }) => (
                <SidebarMenuItem key={to}>
                  <SidebarMenuButton
                    isActive={pathname === to}
                    render={<Link to={to} onClick={closeMobile} />}
                  >
                    <Icon className="size-4" />
                    <span>{label}</span>
                  </SidebarMenuButton>
                </SidebarMenuItem>
              ))}
            </SidebarMenu>
          </SidebarGroupContent>
        </SidebarGroup>
      </SidebarContent>

      <SidebarFooter className="border-t border-sidebar-border p-3 pb-[max(0.75rem,env(safe-area-inset-bottom))]">
        <div className="flex items-center justify-between gap-2 text-xs">
          <div className="min-w-0">
            <p className="truncate font-medium text-sidebar-foreground">{username}</p>
            <p className="truncate text-muted-foreground">
              profile: <span className="font-mono">{profileSlug}</span>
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
              onClick={onLogout}
            >
              <SignOutIcon className="size-4" />
            </Button>
          </div>
        </div>
      </SidebarFooter>
    </Sidebar>
  );
}

function MobileHeader() {
  const navigate = useNavigate();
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
  );
}

function AppShell() {
  const queryClient = useQueryClient();

  const authQuery = useQuery({
    queryKey: ["auth-status"],
    queryFn: api.authStatus,
    retry: false,
  });

  const healthQuery = useQuery({
    queryKey: ["health"],
    queryFn: api.health,
    refetchInterval: 30_000,
  });

  const logoutMutation = useMutation({
    mutationFn: api.logout,
    onSuccess: () => {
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
    <div className="min-h-0 flex-1 overflow-y-auto p-4 pb-[max(1rem,env(safe-area-inset-bottom))] md:p-6">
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
            Phase 0 & 1 foundation is active: authentication, SQLite WAL + FTS5 storage, profile
            isolation, OpenAI-compat streaming, resumable SSE, and embedded Base UI delivery are
            live.
          </CardContent>
        </Card>
      </div>
    </div>
  );
}

function SessionPage() {
  const { sessionId } = sessionRoute.useParams();
  return <SessionChatView key={sessionId} sessionId={sessionId} />;
}

const rootRoute = createRootRoute({
  component: AppShell,
});

const indexRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/",
  component: NewChatView,
});

const sessionRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/sessions/$sessionId",
  component: SessionPage,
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
