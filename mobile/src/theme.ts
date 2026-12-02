import { useColorScheme } from 'nitro-ui-renderer'

export interface ThemeColors {
  background: number
  surface: number
  surfaceMuted: number
  border: number
  text: number
  textMuted: number
  accent: number
  accentText: number
  userBubble: number
  userBubbleText: number
  toolSurface: number
  success: number
  warning: number
  error: number
}

const LIGHT_THEME: ThemeColors = {
  background: 0xfafaf9ff, // stone-50
  surface: 0xffffffff,
  surfaceMuted: 0xf5f5f4ff, // stone-100
  border: 0xe7e5e4ff, // stone-200
  text: 0x1c1917ff, // stone-900
  textMuted: 0x78716cff, // stone-500
  accent: 0x1c1917ff, // stone-900
  accentText: 0xfafaf9ff, // stone-50
  userBubble: 0x1c1917ff, // stone-900
  userBubbleText: 0xfafaf9ff, // stone-50
  toolSurface: 0xf5f5f4ff, // stone-100
  success: 0x15803dff, // green-700
  warning: 0xb45309ff, // amber-700
  error: 0xb91c1cff, // red-700
}

const DARK_THEME: ThemeColors = {
  background: 0x0c0a09ff, // stone-950
  surface: 0x1c1917ff, // stone-900
  surfaceMuted: 0x292524ff, // stone-800
  border: 0x44403cff, // stone-700
  text: 0xfafaf9ff, // stone-50
  textMuted: 0xa8a29eff, // stone-400
  accent: 0xfafaf9ff, // stone-50
  accentText: 0x0c0a09ff, // stone-950
  userBubble: 0xe7e5e4ff, // stone-200
  userBubbleText: 0x0c0a09ff, // stone-950
  toolSurface: 0x292524ff, // stone-800
  success: 0x4ade80ff, // green-400
  warning: 0xfbbf24ff, // amber-400
  error: 0xf87171ff, // red-400
}

export function useTheme(): { colors: ThemeColors; isDark: boolean } {
  const scheme = useColorScheme()
  const isDark = scheme === 'dark'
  return {
    colors: isDark ? DARK_THEME : LIGHT_THEME,
    isDark,
  }
}
