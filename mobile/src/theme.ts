import { useColorScheme } from 'nitro-ui-renderer'
import {
  DARK_THEME,
  LIGHT_THEME,
  type SyntaxThemeColors,
  type ThemeColors,
} from './themePalette'

export { DARK_THEME, LIGHT_THEME, type SyntaxThemeColors, type ThemeColors }

export function useTheme(): { colors: ThemeColors; isDark: boolean } {
  const scheme = useColorScheme()
  const isDark = scheme === 'dark'
  return {
    colors: isDark ? DARK_THEME : LIGHT_THEME,
    isDark,
  }
}
