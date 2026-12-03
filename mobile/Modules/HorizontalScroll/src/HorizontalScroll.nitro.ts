import { Android, iOS } from 'nitro-core'
import type { View } from 'nitro-ui-renderer/hybrids'

export * from '#nitro/HorizontalScroll'

/** Horizontal-only native scroll view (UIScrollView on iOS, HorizontalScrollView on Android). */
@iOS({ language: 'swift', implementation: { className: 'HybridHorizontalScroll' } })
@Android({ language: 'kotlin', implementation: { className: 'HybridHorizontalScroll' } })
export declare class HorizontalScroll extends View {
  public constructor()
  /** Shows the horizontal scroll indicator when content overflows. Defaults to true. */
  showsHorizontalScrollIndicator: boolean
  /** Optional explicit minimum content width in points (useful for fixed-column tables). */
  contentWidth?: number
}
