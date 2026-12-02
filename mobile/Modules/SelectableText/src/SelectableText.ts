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

type RawSelectableTextProps = Omit<SharedViewProps, 'children'> & {
  text?: string
  color?: ColorValue
  fontSize?: number
  fontWeight?: SelectableFontWeight
  lineHeight?: number
  textAlign?: SelectableTextAlignment
  monospace?: boolean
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
})

/**
 * Natively selectable text view backed by a read-only UITextView on iOS.
 * Wraps the registered host view so string `children` are passed via the `text` prop
 * (NitroUI's host reconciler only enables `shouldSetTextContent` for built-in `'Text'`).
 */
export function SelectableText({ children, text, ...rest }: SelectableTextProps) {
  const resolvedText =
    text !== undefined ? text : Array.isArray(children) ? children.join('') : children
  return createElement(RawSelectableText, { ...rest, text: resolvedText })
}
