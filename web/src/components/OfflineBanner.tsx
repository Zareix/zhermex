import { WifiSlashIcon } from "@phosphor-icons/react"
import { onlineManager, useQuery } from "@tanstack/react-query"
import { useSyncExternalStore } from "react"

import { ApiClientError, api } from "@/lib/api"

function useIsOnline(): boolean {
  return useSyncExternalStore(
    (cb) => onlineManager.subscribe(cb),
    () => onlineManager.isOnline(),
  )
}

function isNetworkError(err: unknown): boolean {
  if (err instanceof ApiClientError) {
    // 599 is the desktop proxy's "server unreachable" pseudo status;
    // 502-504 are gateway errors from a proxy in front of a down server;
    // 404 means the upstream route is gone (server fully down behind a proxy).
    return err.status === 599 || err.status === 404 || (err.status >= 502 && err.status <= 504)
  }
  return true
}

/**
 * Full-screen fallback when the app has no cached auth state to work with.
 * Shows cached content instead as soon as the persisted query cache has data.
 */
export function OfflineBanner() {
  const isOnline = useIsOnline()
  // Passive observer on the auth-status entry AppShell already fetches: lets us
  // detect an unreachable server even when navigator.onLine stays true.
  const authStatus = useQuery({
    queryKey: ["auth-status"],
    queryFn: api.authStatus,
    enabled: false,
    retry: false,
  })

  const unreachable = !isOnline || (authStatus.isError && isNetworkError(authStatus.error))

  if (!unreachable) return null

  return (
    <div className="pointer-events-none fixed inset-x-0 top-0 z-50 flex justify-center pt-2">
      <div className="flex items-center gap-2 rounded-full border border-amber-500/40 bg-amber-500/10 px-3 py-1.5 text-xs font-medium text-amber-600 shadow-sm backdrop-blur-md dark:text-amber-400">
        <WifiSlashIcon className="size-3.5" />
        <span>Offline — showing cached data</span>
      </div>
    </div>
  )
}
