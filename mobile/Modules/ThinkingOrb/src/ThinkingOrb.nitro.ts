import { Android, iOS } from 'nitro-core'
import type { View } from 'nitro-ui-renderer/hybrids'

export * from '#nitro/ThinkingOrb'

/** Wraps the vendored SwiftUI `ThinkingOrbsKit`; Android is a rejecting stub. */
@iOS({ language: 'swift', implementation: { className: 'HybridThinkingOrb' } })
@Android({ language: 'kotlin', implementation: { className: 'HybridThinkingOrb' } })
export declare class ThinkingOrb extends View {
  public constructor()
  /** One of the nine orb states (working, searching, solving, ...). */
  state: string
  /** auto | dark | light (default auto). */
  theme: string
  /** Multiplier on the preset's baked speed (default 1). */
  speed: number
  paused: boolean
  /** Rendered point size; geometry preset switches at 40pt (px64 vs px20). */
  size: number
}
