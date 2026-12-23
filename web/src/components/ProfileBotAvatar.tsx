import { BotAvatar, botAvatarPalette, botAvatarShapes } from "bot-avatars"
import type { ComponentProps, ReactNode } from "react"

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
  interactive = false,
  title,
  className,
  ref,
}: {
  profile: Pick<ProfileRecord, "slug" | "avatar">
  size?: number
  paused?: boolean
  state?: ComponentProps<typeof BotAvatar>["state"]
  /** Enable pointer play and default hop/spin timing (large New chat avatar). */
  interactive?: boolean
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
      interactive={interactive}
      // Par défaut, saut sans tour complet et pas de saut spontané en idle :
      // trop d'agitation pour un avatar de 20 px dans la sidebar.
      jumpSpin={interactive ? undefined : 0}
      jumpEvery={interactive ? undefined : 0}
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
      className={cn(
        "cursor-pointer rounded-md border px-2 py-1 text-xs capitalize transition-colors",
        active
          ? "border-primary bg-primary/10 font-medium text-primary"
          : "border-transparent bg-muted text-muted-foreground hover:text-foreground",
      )}
    >
      {children}
    </button>
  )
}

function PickerRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <>
      <span className="pt-1 text-xs font-medium text-muted-foreground">{label}</span>
      <div className="flex flex-wrap items-center gap-1.5">{children}</div>
    </>
  )
}

/** Body-type grid + colour + accessories, used when creating or editing a profile. */
export function BotAvatarPicker({
  value,
  onChange,
}: {
  value: ProfileAvatar
  onChange: (next: ProfileAvatar) => void
}) {
  const patch = (p: Partial<ProfileAvatar>) => onChange({ ...value, ...p })
  const a = value
  const resolvedColor = a.color ?? botAvatarPalette[a.bot as BotAvatarType]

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
                "flex cursor-pointer items-center justify-center rounded-lg p-0.5 transition-colors",
                a.bot === type ? "bg-primary/15 ring-1 ring-primary" : "hover:bg-muted",
              )}
            >
              <BotAvatar type={type} size={30} paused interactive={false} />
            </button>
          ))}
        </div>
      </div>

      <div className="grid grid-cols-[4.5rem_1fr] items-start gap-x-3 gap-y-2.5 rounded-lg border border-border/70 bg-muted/20 p-3">
        <PickerRow label="Color">
          <input
            type="color"
            aria-label="Body colour"
            value={resolvedColor}
            onChange={(e) => patch({ color: e.target.value })}
            className="size-6 cursor-pointer rounded border border-border bg-transparent p-0.5"
          />
          <span className="font-mono text-[11px] text-muted-foreground uppercase">
            {resolvedColor}
          </span>
          {a.color && (
            <Chip active={false} onClick={() => patch({ color: undefined })}>
              auto
            </Chip>
          )}
        </PickerRow>

        <PickerRow label="Shading">
          {SHADINGS.map((shading) => (
            <Chip
              key={shading}
              active={(a.shading ?? "fabric") === shading}
              onClick={() => patch({ shading })}
            >
              {shading}
            </Chip>
          ))}
        </PickerRow>

        <PickerRow label="Face">
          <Chip active={a.face !== "mouth"} onClick={() => patch({ face: "eyes" })}>
            eyes
          </Chip>
          <Chip active={a.face === "mouth"} onClick={() => patch({ face: "mouth" })}>
            mouth
          </Chip>
        </PickerRow>

        <PickerRow label="Hat">
          {HATS.map((hat) => (
            <Chip key={hat} active={(a.hat ?? "none") === hat} onClick={() => patch({ hat })}>
              {hat}
            </Chip>
          ))}
        </PickerRow>

        <PickerRow label="Glasses">
          {GLASSES.map((glasses) => (
            <Chip
              key={glasses}
              active={(a.glasses ?? "none") === glasses}
              onClick={() => patch({ glasses })}
            >
              {glasses}
            </Chip>
          ))}
        </PickerRow>

        <PickerRow label="Extras">
          <Chip
            active={a.headphones === true}
            onClick={() => patch({ headphones: a.headphones ? undefined : true })}
          >
            headphones
          </Chip>
          <Chip
            active={a.bow_tie === true}
            onClick={() => patch({ bow_tie: a.bow_tie ? undefined : true })}
          >
            bow tie
          </Chip>
        </PickerRow>
      </div>
    </div>
  )
}
