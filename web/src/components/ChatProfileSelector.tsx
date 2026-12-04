import { CaretDownIcon, CheckIcon } from "@phosphor-icons/react"
import { useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"

import { ProfileBotAvatar } from "@/components/ProfileBotAvatar"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { InputGroupButton } from "@/components/ui/input-group"
import { api, setActiveProfileSlug } from "@/lib/api"

/**
 * Profile selector for the chat input, next to the model selector. Selecting a
 * profile switches the active one (same as the sidebar footer switcher): the
 * next message starts a session in that profile's own memory & skills.
 */
export function ChatProfileSelector() {
  const navigate = useNavigate()
  const queryClient = useQueryClient()

  // Same keys as AppShell / ProfileSwitcher: reactive to profile switches and
  // invalidated by them.
  const authQuery = useQuery({ queryKey: ["auth-status"], queryFn: api.authStatus })
  const profilesQuery = useQuery({
    queryKey: ["profiles"],
    queryFn: api.listProfiles,
    staleTime: 60_000,
  })

  const activeSlug = authQuery.data?.active_profile?.slug
  const profiles = profilesQuery.data ?? []
  const active = profiles.find((p) => p.slug === activeSlug)

  if (!activeSlug) return null

  const switchToProfile = async (slug: string) => {
    if (slug === activeSlug) return
    setActiveProfileSlug(slug)
    await navigate({ to: "/" })
    await queryClient.invalidateQueries()
  }

  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <InputGroupButton
            type="button"
            size="sm"
            variant="ghost"
            aria-label="Select profile"
            className="max-w-48 gap-1.5 text-xs text-muted-foreground hover:text-foreground"
          />
        }
      >
        <ProfileBotAvatar profile={{ slug: activeSlug, avatar: active?.avatar }} size={18} />
        <span className="hidden truncate sm:inline">{active?.display_name ?? activeSlug}</span>
        <CaretDownIcon className="size-3.5 shrink-0 opacity-70" />
      </DropdownMenuTrigger>
      <DropdownMenuContent side="top" align="start" className="max-h-72 w-64">
        <DropdownMenuGroup>
          <DropdownMenuLabel className="font-mono text-[11px]">Profiles</DropdownMenuLabel>
          {profiles.map((p) => {
            const isActive = p.slug === activeSlug
            return (
              <DropdownMenuItem
                key={p.id}
                onClick={() => void switchToProfile(p.slug)}
                className="gap-2"
              >
                <ProfileBotAvatar profile={p} size={22} />
                <div className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate font-medium">{p.display_name}</span>
                  <span className="truncate font-mono text-[11px] text-muted-foreground">
                    {p.slug}
                  </span>
                </div>
                {isActive && <CheckIcon className="size-4 shrink-0 text-primary" />}
              </DropdownMenuItem>
            )
          })}
        </DropdownMenuGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
