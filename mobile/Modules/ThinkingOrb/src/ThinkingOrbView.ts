import { createElement } from 'react'
import { registerView, viewPropsSetters, type SharedViewProps } from 'nitro-ui-renderer'
import { ThinkingOrb } from './ThinkingOrb.nitro'

type RawThinkingOrbProps = SharedViewProps & {
  state?: string
  theme?: string
  speed?: number
  paused?: boolean
  size?: number
}

declare module 'nitro-ui-renderer' {
  interface ViewDefinitionMap {
    ThinkingOrb: { view: ThinkingOrb; props: RawThinkingOrbProps }
  }
}

const RawThinkingOrb = registerView('ThinkingOrb', () => new ThinkingOrb(), {
  ...viewPropsSetters,
  state: (view, value) => {
    view.state = value ?? 'working'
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

export interface ThinkingOrbViewProps extends RawThinkingOrbProps {}

/** Native thinking-orb indicator (vendored ThinkingOrbsKit, iOS). */
export function ThinkingOrbView({ state, theme, speed, paused, size, ...rest }: ThinkingOrbViewProps) {
  return createElement(RawThinkingOrb, {
    ...rest,
    state,
    theme,
    speed,
    paused,
    size,
  })
}
