import { BotAvatar, botAvatarPalette, botAvatarShapes } from "bot-avatars"
import type { ComponentProps } from "react"

import type { ProfileAvatar, ProfileRecord } from "@/lib/api"
import { cn } from "@/lib/utils"

type BotAvatarType = NonNullable<ComponentProps<typeof BotAvatar>["type"]>

export const BOT_AVATAR_TYPES = Object.keys(botAvatarShapes) as BotAvatarType[]

/**
 * Deterministic avatar for profiles without a custom one: hash the slug into
 * the 18 body types, so pre-existing profiles are differentiated too.
 */
export function defaultProfileAvatar(slug: string): ProfileAvatar {
  let hash = 0
  for (let i = 0; i < slug.length; i++) {
    hash = (hash * 31 + slug.charCodeAt(i)) >>> 0
  }
  return { bot: BOT_AVATAR_TYPES[hash % BOT_AVATAR_TYPES.length] }
}

export function profileAvatarOf(profile: Pick<ProfileRecord, "slug" | "avatar">): ProfileAvatar {
  return profile.avatar ?? defaultProfileAvatar(profile.slug)
}

function avatarProps(avatar: ProfileAvatar) {
  return {
    type: avatar.bot as BotAvatarType,
    color: avatar.color,
    shading: avatar.shading,
    hat: avatar.hat === "none" ? undefined : avatar.hat,
    glasses: avatar.glasses === "none" ? undefined : avatar.glasses,
    headphones: avatar.headphones || undefined,
    bowTie: avatar.bow_tie || undefined,
    face: avatar.face === "mouth" ? "mouth" : undefined,
  } as const
}

/** A profile's bot identity, rendered with the `bot-avatars` package. */
export function ProfileBotAvatar({
  profile,
  size = 20,
  paused = false,
  state = "default",
  title,
  className,
  ref,
}: {
  profile: Pick<ProfileRecord, "slug" | "avatar">
  size?: number
  paused?: boolean
  state?: ComponentProps<typeof BotAvatar>["state"]
  title?: string
  className?: string
  /** React 19: forwarded to the underlying canvas (favicon capture, etc.). */
  ref?: ComponentProps<typeof BotAvatar>["ref"]
}) {
  return (
    <BotAvatar
      ref={ref}
      {...avatarProps(profileAvatarOf(profile))}
      state={state}
      size={size}
      paused={paused}
      interactive={false}
      // Saut sans tour complet, et plus de saut spontané en idle : le spin
      // et le hop toutes les ~8 s font trop d'agitation pour un avatar
      // de 20 px dans la sidebar.
      jumpSpin={0}
      jumpEvery={0}
      title={title}
      className={cn("shrink-0", className)}
    />
  )
}

const SHADINGS = ["fabric", "plastic", "crisp", "smooth", "flat"] as const
const HATS = ["none", "beret", "beanie", "party", "crown"] as const
const GLASSES = ["none", "round", "square", "shades"] as const

function Chip({
  active,
  onClick,
  children,
}: {
  active: boolean
  onClick: () => void
  children: string
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`rounded-md border px-2 py-1 text-xs transition-colors ${
        active
          ? "border-primary bg-primary/10 text-primary"
          : "border-transparent bg-muted text-muted-foreground hover:text-foreground"
      }`}
    >
      {children}
    </button>
  )
}

/** Body-type grid + colour + accessories, used when creating a profile. */
export function BotAvatarPicker({
  value,
  onChange,
}: {
  value: ProfileAvatar
  onChange: (next: ProfileAvatar) => void
}) {
  const patch = (p: Partial<ProfileAvatar>) => onChange({ ...value, ...p })
  const a = value

  return (
    <div className="space-y-3">
      <div className="flex items-center gap-3">
        <BotAvatar {...avatarProps(a)} size={56} className="shrink-0" />
        <div
          role="radiogroup"
          aria-label="Bot type"
          className="grid flex-1 grid-cols-6 gap-1 sm:grid-cols-9"
        >
          {BOT_AVATAR_TYPES.map((type) => (
            <button
              key={type}
              type="button"
              role="radio"
              aria-checked={a.bot === type}
              title={type}
              onClick={() => patch({ bot: type })}
              className={cn(
                "flex items-center justify-center rounded-lg p-0.5 transition-colors",
                a.bot === type ? "bg-primary/15 ring-1 ring-primary" : "hover:bg-muted",
              )}
            >
              <BotAvatar type={type} size={30} paused interactive={false} />
            </button>
          ))}
        </div>
      </div>

      <div className="flex items-center gap-2">
        <span className="text-xs text-muted-foreground">Couleur</span>
        <input
          type="color"
          aria-label="Body colour"
          value={a.color ?? botAvatarPalette[a.bot as BotAvatarType]}
          onChange={(e) => patch({ color: e.target.value })}
          className="size-6 cursor-pointer rounded border border-border bg-transparent p-0.5"
        />
        {a.color && (
          <Chip active={false} onClick={() => patch({ color: undefined })}>
            Auto
          </Chip>
        )}
        <span className="ml-2 text-xs text-muted-foreground">Matière</span>
        <div className="flex flex-wrap gap-1">
          {SHADINGS.map((shading) => (
            <Chip
              key={shading}
              active={(a.shading ?? "fabric") === shading}
              onClick={() => patch({ shading: shading })}
            >
              {shading}
            </Chip>
          ))}
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <span className="text-xs text-muted-foreground">Chapeau</span>
        {HATS.map((hat) => (
          <Chip key={hat} active={(a.hat ?? "none") === hat} onClick={() => patch({ hat: hat })}>
            {hat}
          </Chip>
        ))}
        <span className="ml-2 text-xs text-muted-foreground">Lunettes</span>
        {GLASSES.map((glasses) => (
          <Chip
            key={glasses}
            active={(a.glasses ?? "none") === glasses}
            onClick={() => patch({ glasses: glasses })}
          >
            {glasses}
          </Chip>
        ))}
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <Chip active={a.face !== "mouth"} onClick={() => patch({ face: "eyes" })}>
          Yeux
        </Chip>
        <Chip active={a.face === "mouth"} onClick={() => patch({ face: "mouth" })}>
          Bouche
        </Chip>
        <Chip
          active={a.headphones === true}
          onClick={() => patch({ headphones: a.headphones ? undefined : true })}
        >
          Casque
        </Chip>
        <Chip
          active={a.bow_tie === true}
          onClick={() => patch({ bow_tie: a.bow_tie ? undefined : true })}
        >
          Nœud papillon
        </Chip>
      </div>
    </div>
  )
}
