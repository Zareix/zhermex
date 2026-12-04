import { createElement } from 'react'
import { registerView, viewPropsSetters, type SharedViewProps } from 'nitro-ui-renderer'
import { BotAvatar } from './BotAvatar.nitro'

type RawBotAvatarProps = SharedViewProps & {
  botType?: string
  state?: string
  color?: string
  shading?: string
  face?: string
  theme?: string
  speed?: number
  paused?: boolean
  size?: number
}

declare module 'nitro-ui-renderer' {
  interface ViewDefinitionMap {
    BotAvatar: { view: BotAvatar; props: RawBotAvatarProps }
  }
}

const RawBotAvatar = registerView('BotAvatar', () => new BotAvatar(), {
  ...viewPropsSetters,
  botType: (view, value) => {
    view.botType = value ?? 'clover'
  },
  state: (view, value) => {
    view.state = value ?? 'default'
  },
  // Native bridge rejects null for String props; optional props just keep
  // their current value (default avatars always send a color from the app).
  color: (view, value) => {
    if (typeof value === 'string') view.color = value
  },
  shading: (view, value) => {
    view.shading = value ?? 'fabric'
  },
  face: (view, value) => {
    if (typeof value === 'string') view.face = value
  },
  theme: (view, value) => {
    view.theme = value ?? 'auto'
  },
  speed: (view, value) => {
    view.speed = value ?? 1
  },
  paused: (view, value) => {
    view.paused = value ?? false
  },
  size: (view, value) => {
    view.size = value ?? 20
  },
})

export interface BotAvatarViewProps extends RawBotAvatarProps {}

/** Native animated bot avatar (vendored BotAvatarsKit, iOS). */
export function BotAvatarView({
  botType,
  state,
  color,
  shading,
  face,
  theme,
  speed,
  paused,
  size,
  ...rest
}: BotAvatarViewProps) {
  return createElement(RawBotAvatar, {
    ...rest,
    botType,
    state,
    color,
    shading,
    face,
    theme,
    speed,
    paused,
    size,
  })
}
