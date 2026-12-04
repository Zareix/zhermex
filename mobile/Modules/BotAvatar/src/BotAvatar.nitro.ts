import { Android, iOS } from 'nitro-core'
import type { View } from 'nitro-ui-renderer/hybrids'

export * from '#nitro/BotAvatar'

/** Wraps the vendored SwiftUI `BotAvatarsKit`; Android is a rejecting stub. */
@iOS({ language: 'swift', implementation: { className: 'HybridBotAvatar' } })
@Android({ language: 'kotlin', implementation: { className: 'HybridBotAvatar' } })
export declare class BotAvatar extends View {
  public constructor()
  /** One of the 18 body types (clover, cat, star, drop, ...). */
  botType: string
  /** default (idle) | working | sleeping. */
  state: string
  /** Optional body colour override, a CSS hex colour like #ff5c8a. */
  color?: string
  /** fabric | plastic | crisp | smooth | flat (default fabric). */
  shading: string
  /** eyes | mouth. */
  face?: string
  /** auto | dark | light (default auto). */
  theme: string
  speed: number
  paused: boolean
  /** Rendered point size (default 20). */
  size: number
}
