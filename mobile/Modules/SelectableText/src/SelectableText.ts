import { createElement } from 'react'
import {
  processColor,
  registerView,
  viewPropsSetters,
  type ColorValue,
  type SharedViewProps,
} from 'nitro-ui-renderer'
import {
  NativeSelectableText,
  type SelectableFontWeight,
  type SelectableTextAlignment,
} from './NativeSelectableText.nitro'
import type { SelectableTextRun } from './SelectableTextRun'

type RawSelectableTextProps = Omit<SharedViewProps, 'children'> & {
  text?: string
  runs?: SelectableTextRun[]
  color?: ColorValue
  fontSize?: number
  fontWeight?: SelectableFontWeight
  lineHeight?: number
  textAlign?: SelectableTextAlignment
  monospace?: boolean
  linkColor?: ColorValue
  noWrap?: boolean
}

export type SelectableTextProps = RawSelectableTextProps & {
  children?: string | string[]
}

declare module 'nitro-ui-renderer' {
  interface ViewDefinitionMap {
    SelectableText: { view: NativeSelectableText; props: RawSelectableTextProps }
  }
}

const RawSelectableText = registerView('SelectableText', () => new NativeSelectableText(), {
  ...viewPropsSetters,
  text: (view, value) => {
    view.text = value
  },
  runs: (view, value) => {
    view.runs = value
  },
  color: (view, value) => {
    view.color = value === undefined ? 0x000000ff : processColor(value)
  },
  fontSize: (view, value) => {
    view.fontSize = value ?? 15
  },
  fontWeight: (view, value) => {
    view.fontWeight = value ?? 'regular'
  },
  lineHeight: (view, value) => {
    view.lineHeight = value
  },
  textAlign: (view, value) => {
    view.textAlign = value
  },
  monospace: (view, value) => {
    view.monospace = value ?? false
  },
  linkColor: (view, value) => {
    view.linkColor = value === undefined ? undefined : processColor(value)
  },
  noWrap: (view, value) => {
    view.noWrap = value ?? false
  },
})

/**
 * Natively selectable text view backed by a read-only UITextView on iOS and TextView on Android.
 * Supports plain text (`children` / `text`) as well as rich styled `runs` (bold, italic,
 * strikethrough, inline code, links, syntax-highlighting colors).
 */
export function SelectableText({ children, text, runs, ...rest }: SelectableTextProps) {
  const resolvedText =
    runs !== undefined
      ? undefined
      : text !== undefined
        ? text
        : Array.isArray(children)
          ? children.join('')
          : children
  return createElement(RawSelectableText, { ...rest, text: resolvedText, runs })
}
