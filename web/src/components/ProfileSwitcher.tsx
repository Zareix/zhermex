import { CaretUpDownIcon, CheckIcon, PlusIcon, UserCircleIcon } from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import { type FormEvent, useState } from "react"

import {
  BotAvatarPicker,
  ProfileBotAvatar,
  defaultProfileAvatar,
} from "@/components/ProfileBotAvatar"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  ResponsiveDialog,
  ResponsiveDialogBody,
  ResponsiveDialogContent,
  ResponsiveDialogDescription,
  ResponsiveDialogFooter,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
} from "@/components/ui/responsive-dialog"
import { ApiClientError, api, setActiveProfileSlug } from "@/lib/api"
import type { ProfileAvatar } from "@/lib/api"

export function ProfileSwitcher({
  username,
  activeProfileSlug,
  onSwitched,
}: {
  username: string
  activeProfileSlug: string
  onSwitched?: () => void
}) {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const [createOpen, setCreateOpen] = useState(false)
  const [slug, setSlug] = useState("")
  const [displayName, setDisplayName] = useState("")
  // null = auto: a deterministic bot derived from the slug.
  const [avatar, setAvatar] = useState<ProfileAvatar | null>(null)
  const [error, setError] = useState<string | null>(null)

  const profilesQuery = useQuery({
    queryKey: ["profiles"],
    queryFn: api.listProfiles,
    staleTime: 60_000,
  })

  const switchToProfile = async (nextSlug: string) => {
    if (nextSlug === activeProfileSlug) return
    setActiveProfileSlug(nextSlug)
    onSwitched?.()
    await navigate({ to: "/" })
    await queryClient.invalidateQueries()
  }

  const createMutation = useMutation({
    mutationFn: () =>
      api.createProfile({
        slug: slug.trim().toLowerCase(),
        display_name: displayName.trim() || slug.trim(),
        avatar: avatar ?? undefined,
      }),
    onSuccess: async (created) => {
      setError(null)
      setSlug("")
      setDisplayName("")
      setAvatar(null)
      setCreateOpen(false)
      await switchToProfile(created.slug)
    },
    onError: (err) => {
      setError(err instanceof ApiClientError ? err.message : "Failed to create profile")
    },
  })

  const profiles = profilesQuery.data ?? []
  const activeProfile = profiles.find((p) => p.slug === activeProfileSlug)

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          render={
            <button
              type="button"
              className="flex min-w-0 flex-1 cursor-pointer items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left transition-colors hover:bg-sidebar-accent hover:text-sidebar-accent-foreground"
            />
          }
        >
          <div className="min-w-0 flex-1">
            <p className="truncate text-xs font-medium text-sidebar-foreground">{username}</p>
            <p className="truncate text-[11px] text-muted-foreground">
              {activeProfile?.display_name ?? activeProfileSlug}{" "}
              <span className="font-mono opacity-75">({activeProfileSlug})</span>
            </p>
          </div>
          <CaretUpDownIcon className="size-3.5 shrink-0 text-muted-foreground" />
        </DropdownMenuTrigger>

        <DropdownMenuContent side="top" align="start" className="w-56">
          <DropdownMenuGroup>
            <DropdownMenuLabel>Profiles</DropdownMenuLabel>
            {profiles.length === 0 ? (
              <DropdownMenuItem disabled>
                <UserCircleIcon className="size-4" />
                <span className="font-mono">{activeProfileSlug}</span>
              </DropdownMenuItem>
            ) : (
              profiles.map((p) => {
                const isActive = p.slug === activeProfileSlug
                return (
                  <DropdownMenuItem key={p.id} onClick={() => void switchToProfile(p.slug)}>
                    <ProfileBotAvatar profile={p} size={24} />
                    <div className="flex min-w-0 flex-1 flex-col">
                      <span className="truncate font-medium">{p.display_name}</span>
                      <span className="truncate font-mono text-[11px] text-muted-foreground">
                        {p.slug}
                      </span>
                    </div>
                    {isActive && <CheckIcon className="size-4 shrink-0 text-primary" />}
                  </DropdownMenuItem>
                )
              })
            )}
          </DropdownMenuGroup>
          <DropdownMenuSeparator />
          <DropdownMenuItem
            onClick={() => {
              setError(null)
              setCreateOpen(true)
            }}
          >
            <PlusIcon className="size-4" />
            <span>New profile</span>
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>

      <ResponsiveDialog open={createOpen} onOpenChange={setCreateOpen}>
        <ResponsiveDialogContent className="sm:max-w-md">
          <ResponsiveDialogHeader>
            <ResponsiveDialogTitle>Create profile</ResponsiveDialogTitle>
            <ResponsiveDialogDescription>
              Create an isolated profile with its own memory, skills, sessions, crons, and config.
            </ResponsiveDialogDescription>
          </ResponsiveDialogHeader>

          <form
            className="flex min-h-0 flex-1 flex-col md:gap-4"
            onSubmit={(e: FormEvent) => {
              e.preventDefault()
              createMutation.mutate()
            }}
          >
            <ResponsiveDialogBody className="space-y-3">
              {error && (
                <Alert variant="destructive">
                  <AlertDescription>{error}</AlertDescription>
                </Alert>
              )}
              <div className="space-y-1.5">
                <Label htmlFor="profile-slug">Slug</Label>
                <Input
                  id="profile-slug"
                  required
                  value={slug}
                  onChange={(e) => setSlug(e.target.value)}
                  placeholder="work"
                  className="font-mono"
                />
                <p className="text-[11px] text-muted-foreground">
                  Lowercase letters, digits, <code>-</code> or <code>_</code>.
                </p>
              </div>
              <div className="space-y-1.5">
                <Label htmlFor="profile-display-name">Display name</Label>
                <Input
                  id="profile-display-name"
                  required
                  value={displayName}
                  onChange={(e) => setDisplayName(e.target.value)}
                  placeholder="Work Assistant"
                />
              </div>
              <div className="space-y-1.5">
                <div className="flex items-center justify-between">
                  <Label>Avatar</Label>
                  {avatar && (
                    <button
                      type="button"
                      className="text-[11px] text-muted-foreground underline-offset-2 hover:underline"
                      onClick={() => setAvatar(null)}
                    >
                      Auto (déterminé par le slug)
                    </button>
                  )}
                </div>
                <BotAvatarPicker
                  value={avatar ?? defaultProfileAvatar(slug.trim().toLowerCase() || "profile")}
                  onChange={setAvatar}
                />
              </div>
            </ResponsiveDialogBody>
            <ResponsiveDialogFooter>
              <Button type="button" variant="outline" onClick={() => setCreateOpen(false)}>
                Cancel
              </Button>
              <Button
                type="submit"
                disabled={!slug.trim() || !displayName.trim() || createMutation.isPending}
              >
                {createMutation.isPending ? "Creating..." : "Create & switch"}
              </Button>
            </ResponsiveDialogFooter>
          </form>
        </ResponsiveDialogContent>
      </ResponsiveDialog>
    </>
  )
}
