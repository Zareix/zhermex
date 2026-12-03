import { Android, iOS } from 'nitro-core'
import type { View } from 'nitro-ui-renderer/hybrids'
import type { SelectableTextRun } from './SelectableTextRun'

export * from '#nitro/NativeSelectableText'

export type SelectableFontWeight = 'regular' | 'medium' | 'semibold' | 'bold'
export type SelectableTextAlignment = 'start' | 'center' | 'end' | 'justify'

/** Read-only natively selectable text view (UITextView on iOS, TextView on Android). */
@iOS({ language: 'swift', implementation: { className: 'HybridNativeSelectableText' } })
@Android({ language: 'kotlin', implementation: { className: 'HybridNativeSelectableText' } })
export declare class NativeSelectableText extends View {
  public constructor()
  text?: string
  /** Optional rich attributed text runs. When provided, takes precedence over `text`. */
  runs?: SelectableTextRun[]
  /** Text color as 0xRRGGBBAA. Defaults to opaque black. */
  color: number
  /** Positive text size in points. Defaults to 15. */
  fontSize: number
  /** System font weight. Defaults to regular. */
  fontWeight: SelectableFontWeight
  /** Optional positive line height in points. */
  lineHeight?: number
  /** Horizontal paragraph alignment. */
  textAlign?: SelectableTextAlignment
  /** Uses system monospace font when true (ideal for code blocks). */
  monospace: boolean
  /** Optional 0xRRGGBBAA tint for clickable links. */
  linkColor?: number
  /** Disables word wrapping so long lines measure at their natural width. */
  noWrap: boolean
}
