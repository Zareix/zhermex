import { WarningIcon } from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Outlet, useRouterState } from "@tanstack/react-router"
import * as React from "react"

import { AuthGate } from "@/components/AuthGate"
import { ProfileFavicon } from "@/components/ProfileFavicon"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { SidebarInset, SidebarProvider } from "@/components/ui/sidebar"
import { ToastProvider } from "@/components/ui/toast"
import { UpdateBanner } from "@/components/UpdateBanner"
import { api, setActiveProfileSlug, setLastCodeProfileSlug } from "@/lib/api"
import { isDesktopApp } from "@/lib/desktop"
import { versionMismatch } from "@/lib/version"

import { AppSidebar } from "./AppSidebar"
import { MobileHeader } from "./MobileHeader"

const PROFILE_SLUG_RE = /^[a-zA-Z0-9_-]{1,64}$/

export function AppShell() {
  const queryClient = useQueryClient()
  const searchStr = useRouterState({ select: (s) => s.location.searchStr })
  const lastHandledProfileParam = React.useRef<string | null>(null)

  const authQuery = useQuery({
    queryKey: ["auth-status"],
    queryFn: api.authStatus,
    retry: false,
    // OfflineBanner passively observes this key: keep it fresh to detect a
    // server that goes down while the window stays open.
    refetchInterval: 120_000,
    refetchIntervalInBackground: false,
  })

  const healthQuery = useQuery({
    queryKey: ["health"],
    queryFn: api.health,
    refetchInterval: 60_000,
    refetchIntervalInBackground: false,
  })

  const desktopVersionQuery = useQuery({
    queryKey: ["desktop-version"],
    queryFn: () => window.zhermexDesktop!.getVersion(),
    enabled: isDesktopApp(),
    // Default staleTime (10s), NOT Infinity: the persisted query cache would
    // otherwise pin the version of the previous app install forever (same
    // localStorage across app updates), keeping a stale mismatch banner alive.
  })

  // Desktop vs server compatibility: health is polled (60s), so a server
  // upgrade or reconnect is picked up without a reload.
  const versionMismatchInfo =
    isDesktopApp() && desktopVersionQuery.data && healthQuery.data?.version
      ? versionMismatch(desktopVersionQuery.data, healthQuery.data.version)
      : null

  const logoutMutation = useMutation({
    mutationFn: api.logout,
    onSuccess: () => {
      setActiveProfileSlug(null)
      setLastCodeProfileSlug(null)
      queryClient.clear()
      queryClient.invalidateQueries({ queryKey: ["auth-status"] })
      // Desktop shell: drop the keychain token and reopen onboarding.
      void window.zhermexDesktop?.logout()
    },
  })

  // Apply `?profile=<slug>` from notification deep links when already mounted on another profile.
  const activeProfileSlug = authQuery.data?.active_profile?.slug
  React.useEffect(() => {
    const requested = new URLSearchParams(searchStr).get("profile")?.trim()
    if (!requested || !PROFILE_SLUG_RE.test(requested)) {
      lastHandledProfileParam.current = null
      return
    }
    if (!activeProfileSlug || requested === activeProfileSlug) return
    if (lastHandledProfileParam.current === requested) return
    lastHandledProfileParam.current = requested
    setActiveProfileSlug(requested)
    void queryClient.invalidateQueries()
  }, [searchStr, activeProfileSlug, queryClient])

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

  // Incompatible major: the API surface may drift arbitrarily, refuse to run.
  if (versionMismatchInfo?.level === "block") {
    const { outdated, desktop, server } = versionMismatchInfo
    return (
      <div className="flex min-h-dvh flex-col items-center justify-center gap-2 p-4 text-center text-sm">
        <WarningIcon className="size-8 text-destructive" weight="fill" />
        <p className="font-medium text-destructive">Incompatible versions</p>
        <p className="max-w-md text-balance text-muted-foreground">
          {outdated === "desktop"
            ? `Desktop v${desktop} is too old for server v${server} — update the desktop app.`
            : `Desktop v${desktop} is too new for server v${server} — update the Zhermex server.`}
        </p>
      </div>
    )
  }

  const mismatchBanner =
    versionMismatchInfo?.level === "warn" ? (
      <Alert className="rounded-none border-x-0 border-t-0">
        <WarningIcon weight="fill" />
        <AlertTitle>
          {versionMismatchInfo.outdated === "desktop"
            ? `Desktop v${versionMismatchInfo.desktop} connected to server v${versionMismatchInfo.server} — update the desktop app`
            : `Desktop v${versionMismatchInfo.desktop} connected to server v${versionMismatchInfo.server} — update the Zhermex server`}
        </AlertTitle>
        <AlertDescription>
          Minor version mismatch: some features may misbehave until both sides match.
        </AlertDescription>
      </Alert>
    ) : null

  const { user, active_profile: activeProfile } = authQuery.data
  const desktop = isDesktopApp()

  return (
    <ToastProvider>
      <SidebarProvider className="h-dvh overflow-hidden">
        <ProfileFavicon />
        {desktop && (
          // macOS hiddenInset: thin full-width drag strip replacing the removed title bar.
          <div
            aria-hidden
            className="fixed inset-x-0 top-0 z-50 h-3"
            style={{ WebkitAppRegion: "drag" } as React.CSSProperties}
          />
        )}
        <AppSidebar
          username={user?.username ?? ""}
          profileSlug={activeProfile?.slug ?? "default"}
          onLogout={() => logoutMutation.mutate()}
        />
        <SidebarInset className="flex h-dvh min-h-0 flex-col overflow-hidden">
          <MobileHeader />
          <UpdateBanner />
          {mismatchBanner}
          <main className="flex min-h-0 flex-1 flex-col overflow-hidden">
            <Outlet />
          </main>
        </SidebarInset>
      </SidebarProvider>
    </ToastProvider>
  )
}
