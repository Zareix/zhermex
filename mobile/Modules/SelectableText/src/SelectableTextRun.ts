/** A styled text segment rendered natively inside `SelectableText`. */
export interface SelectableTextRun {
  text: string
  bold?: boolean
  italic?: boolean
  strikethrough?: boolean
  underline?: boolean
  code?: boolean
  href?: string
  /** Optional 0xRRGGBBAA foreground color override for this run. */
  color?: number
  /** Optional 0xRRGGBBAA background color override (e.g. inline code highlight). */
  backgroundColor?: number
}
