import { useQuery } from "@tanstack/react-query"

import { api, getLastCodeProfileSlug, type AuthStatusResponse, type ProfileRecord } from "@/lib/api"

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

/** True when at least one profile has Code enabled (falls back to active `code_enabled` on older servers). */
export function isCodeAvailable(auth?: AuthStatusResponse): boolean {
  if (!auth) return false
  if (auth.code_enabled_by_profile) {
    return Object.values(auth.code_enabled_by_profile).some(Boolean)
  }
  return Boolean(auth.code_enabled)
}

/**
 * Picks a Code-compatible profile slug, preferring the last Code profile used
 * and falling back to the first compatible profile in `profiles` order.
 */
export function pickCompatibleCodeProfile(
  auth?: AuthStatusResponse,
  profiles?: ProfileRecord[],
): string | null {
  const byProfile = auth?.code_enabled_by_profile
  if (!byProfile) return null

  const compatibleSlugs: string[] = []
  const seen = new Set<string>()
  for (const profile of profiles ?? []) {
    if (byProfile[profile.slug]) {
      compatibleSlugs.push(profile.slug)
      seen.add(profile.slug)
    }
  }
  for (const [slug, enabled] of Object.entries(byProfile)) {
    if (enabled && !seen.has(slug)) {
      compatibleSlugs.push(slug)
    }
  }
  if (compatibleSlugs.length === 0) return null

  const last = getLastCodeProfileSlug()
  if (last && compatibleSlugs.includes(last)) return last
  return compatibleSlugs[0]
}
