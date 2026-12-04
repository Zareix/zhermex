import {
  CaretUpDownIcon,
  CheckIcon,
  PencilSimpleIcon,
  PlusIcon,
  UserCircleIcon,
} from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import { type FormEvent, useState } from "react"

import {
  BotAvatarPicker,
  ProfileBotAvatar,
  defaultProfileAvatar,
  profileAvatarOf,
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
import type { ProfileAvatar, ProfileRecord } from "@/lib/api"

type ProfileDialogState = { mode: "create" } | { mode: "edit"; profile: ProfileRecord }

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
  const [dialog, setDialog] = useState<ProfileDialogState | null>(null)
  const [slug, setSlug] = useState("")
  const [displayName, setDisplayName] = useState("")
  // null = auto: a deterministic bot derived from the slug.
  const [avatar, setAvatar] = useState<ProfileAvatar | null>(null)
  // Whether the picker deviated from the profile's current avatar (edit mode
  // only sends the avatar when it did: absent = unchanged, null = auto).
  const [avatarTouched, setAvatarTouched] = useState(false)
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

  const openCreate = () => {
    setError(null)
    setSlug("")
    setDisplayName("")
    setAvatar(null)
    setAvatarTouched(false)
    setDialog({ mode: "create" })
  }

  const openEdit = (profile: ProfileRecord) => {
    setError(null)
    setSlug(profile.slug)
    setDisplayName(profile.display_name)
    setAvatar(profile.avatar ?? defaultProfileAvatar(profile.slug))
    setAvatarTouched(false)
    setDialog({ mode: "edit", profile })
  }

  const closeDialog = () => {
    setDialog(null)
    setSlug("")
    setDisplayName("")
    setAvatar(null)
    setAvatarTouched(false)
  }

  const saveMutation = useMutation({
    mutationFn: async () => {
      if (dialog?.mode === "edit") {
        return api.updateProfile(dialog.profile.slug, {
          display_name: displayName.trim(),
          // Edit: absent = unchanged, null = back to the auto avatar.
          avatar: avatarTouched ? (avatar ?? null) : undefined,
        })
      }
      return api.createProfile({
        slug: slug.trim().toLowerCase(),
        display_name: displayName.trim() || slug.trim(),
        avatar: avatar ?? undefined,
      })
    },
    onSuccess: async (updated) => {
      setError(null)
      const wasCreate = dialog?.mode === "create"
      closeDialog()
      await queryClient.invalidateQueries()
      if (wasCreate) await switchToProfile(updated.slug)
    },
    onError: (err) => {
      setError(err instanceof ApiClientError ? err.message : "Failed to save profile")
    },
  })

  const profiles = profilesQuery.data ?? []
  const activeProfile = profiles.find((p) => p.slug === activeProfileSlug)
  const isEdit = dialog?.mode === "edit"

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
                    <button
                      type="button"
                      aria-label={`Edit profile ${p.slug}`}
                      title="Edit profile"
                      className="rounded p-0.5 text-muted-foreground transition-colors hover:text-foreground"
                      onClick={(e) => {
                        e.stopPropagation()
                        openEdit(p)
                      }}
                    >
                      <PencilSimpleIcon className="size-4" />
                    </button>
                    {isActive && <CheckIcon className="size-4 shrink-0 text-primary" />}
                  </DropdownMenuItem>
                )
              })
            )}
          </DropdownMenuGroup>
          <DropdownMenuSeparator />
          <DropdownMenuItem onClick={openCreate}>
            <PlusIcon className="size-4" />
            <span>New profile</span>
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>

      <ResponsiveDialog open={!!dialog} onOpenChange={(open) => !open && closeDialog()}>
        <ResponsiveDialogContent className="sm:max-w-md">
          <ResponsiveDialogHeader>
            <ResponsiveDialogTitle>
              {isEdit ? "Edit profile" : "Create profile"}
            </ResponsiveDialogTitle>
            <ResponsiveDialogDescription>
              {isEdit
                ? "Update the display name and avatar. The slug never changes."
                : "Create an isolated profile with its own memory, skills, sessions, crons, and config."}
            </ResponsiveDialogDescription>
          </ResponsiveDialogHeader>

          <form
            className="flex min-h-0 flex-1 flex-col md:gap-4"
            onSubmit={(e: FormEvent) => {
              e.preventDefault()
              saveMutation.mutate()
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
                  disabled={isEdit}
                />
                <p className="text-[11px] text-muted-foreground">
                  {isEdit ? (
                    "Immutable: sessions, memory and skills are tied to it."
                  ) : (
                    <>
                      Lowercase letters, digits, <code>-</code> or <code>_</code>.
                    </>
                  )}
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
                  {(isEdit ? avatarTouched : !!avatar) && (
                    <button
                      type="button"
                      className="text-[11px] text-muted-foreground underline-offset-2 hover:underline"
                      onClick={() => {
                        setAvatar(null)
                        setAvatarTouched(true)
                      }}
                    >
                      Auto (déterminé par le slug)
                    </button>
                  )}
                </div>
                <BotAvatarPicker
                  value={
                    avatar ??
                    (isEdit
                      ? profileAvatarOf({ slug, avatar: null })
                      : defaultProfileAvatar(slug.trim().toLowerCase() || "profile"))
                  }
                  onChange={(next) => {
                    setAvatar(next)
                    setAvatarTouched(true)
                  }}
                />
              </div>
            </ResponsiveDialogBody>
            <ResponsiveDialogFooter>
              <Button type="button" variant="outline" onClick={closeDialog}>
                Cancel
              </Button>
              <Button type="submit" disabled={!displayName.trim() || saveMutation.isPending}>
                {saveMutation.isPending ? "Saving..." : isEdit ? "Save" : "Create & switch"}
              </Button>
            </ResponsiveDialogFooter>
          </form>
        </ResponsiveDialogContent>
      </ResponsiveDialog>
    </>
  )
}
