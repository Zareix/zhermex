import { createElement } from 'react'
import {
  registerView,
  View,
  viewPropsSetters,
  type SharedViewProps,
} from 'nitro-ui-renderer'
import { HorizontalScroll } from './HorizontalScroll.nitro'

type RawHorizontalScrollProps = SharedViewProps & {
  showsHorizontalScrollIndicator?: boolean
  contentWidth?: number
}

export interface HorizontalScrollViewProps extends RawHorizontalScrollProps {
  /** Optional layout styles applied to the inner horizontally-expanding content container. */
  contentLayout?: SharedViewProps['layout']
}

declare module 'nitro-ui-renderer' {
  interface ViewDefinitionMap {
    HorizontalScroll: { view: HorizontalScroll; props: RawHorizontalScrollProps }
  }
}

const RawHorizontalScroll = registerView('HorizontalScroll', () => new HorizontalScroll(), {
  ...viewPropsSetters,
  showsHorizontalScrollIndicator: (view, value) => {
    view.showsHorizontalScrollIndicator = value ?? true
  },
  contentWidth: (view, value) => {
    view.contentWidth = value
  },
})

/**
 * Horizontal-only native scroll container suitable for code blocks and GFM tables inside vertical lists.
 * Wraps children in a single non-shrinking content view so both iOS UIScrollView and Android
 * HorizontalScrollView size vertically to content while scrolling freely horizontally.
 */
export function HorizontalScrollView({
  children,
  layout,
  contentLayout,
  showsHorizontalScrollIndicator = true,
  contentWidth,
  ...rest
}: HorizontalScrollViewProps) {
  return createElement(
    RawHorizontalScroll,
    {
      ...rest,
      showsHorizontalScrollIndicator,
      contentWidth,
      layout: {
        flexDirection: 'row',
        overflow: 'hidden',
        ...layout,
      },
    },
    createElement(
      View,
      {
        layout: {
          flexShrink: 0,
          ...contentLayout,
        },
      },
      children,
    ),
  )
}
