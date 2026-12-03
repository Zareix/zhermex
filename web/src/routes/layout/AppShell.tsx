import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Outlet } from "@tanstack/react-router"

import { AuthGate } from "@/components/AuthGate"
import { SidebarInset, SidebarProvider } from "@/components/ui/sidebar"
import { api, setActiveProfileSlug } from "@/lib/api"

import { AppSidebar } from "./AppSidebar"
import { MobileHeader } from "./MobileHeader"

export function AppShell() {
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
