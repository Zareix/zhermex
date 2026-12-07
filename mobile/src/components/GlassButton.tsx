import { useMemo } from 'react'
import { isLiquidGlassSupported, LiquidGlassView } from 'nitro-ui-glass'
import { TapGestureRecognizer, Text, View } from 'nitro-ui-renderer'
import { useTheme } from '../theme'

interface GlassButtonProps {
  label: string
  onPress: () => void
  variant?: 'default' | 'primary' | 'destructive'
  disabled?: boolean
  compact?: boolean
  fullWidth?: boolean
}

export function GlassButton({
  label,
  onPress,
  variant = 'default',
  disabled = false,
  compact = false,
  fullWidth = false,
}: GlassButtonProps) {
  const { colors } = useTheme()

  const gestures = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => {
      if (!disabled) {
        onPress()
      }
    }
    return [tap]
  }, [disabled, onPress])

  const paddingVertical = compact ? 8 : 12
  const paddingHorizontal = compact ? 14 : 18
  const cornerRadius = compact ? 16 : 20

  if (variant === 'primary') {
    return (
      <View
        layout={{
          paddingVertical,
          paddingHorizontal,
          alignItems: 'center',
          justifyContent: 'center',
          alignSelf: fullWidth ? 'stretch' : 'flex-start',
        }}
        style={{
          background: colors.accent,
          cornerRadius,
          opacity: disabled ? 0.5 : 1,
        }}
        gestureRecognizers={gestures}
      >
        <Text fontSize={compact ? 14 : 15} fontWeight="semibold" color={colors.accentText} numberOfLines={1} iosRenderer="core-text">
          {label}
        </Text>
      </View>
    )
  }

  const textColor = variant === 'destructive' ? colors.error : colors.text
  const fallbackBg = isLiquidGlassSupported ? undefined : colors.surfaceMuted

  return (
    <LiquidGlassView
      interactive={!disabled}
      style={{
        cornerRadius,
        background: fallbackBg,
        opacity: disabled ? 0.5 : 1,
      }}
      layout={{
        paddingVertical,
        paddingHorizontal,
        alignItems: 'center',
        justifyContent: 'center',
        alignSelf: fullWidth ? 'stretch' : 'flex-start',
      }}
      gestureRecognizers={gestures}
    >
      <Text fontSize={compact ? 14 : 15} fontWeight="semibold" color={textColor} numberOfLines={1} iosRenderer="core-text">
        {label}
      </Text>
    </LiquidGlassView>
  )
}
