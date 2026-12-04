import { useQuery } from "@tanstack/react-query"

import { api, type ProfileRecord } from "@/lib/api"

/** All profiles; shared cache key with the switchers and selectors. */
export function useProfiles() {
  return useQuery({
    queryKey: ["profiles"],
    queryFn: api.listProfiles,
    staleTime: 60_000,
  })
}

/** Auth status; shared cache key with the offline banner and the shell. */
export function useAuthStatus() {
  return useQuery({ queryKey: ["auth-status"], queryFn: api.authStatus })
}

/** The active profile, resolved from auth-status + profiles. */
export function useActiveProfile(): ProfileRecord | undefined {
  const auth = useAuthStatus()
  const profiles = useProfiles()
  return (profiles.data ?? []).find((p) => p.slug === auth.data?.active_profile?.slug)
}
