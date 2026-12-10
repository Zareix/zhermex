import { memo, useMemo, useRef, useState, type ReactNode } from 'react'
import { SelectableText } from 'app-selectabletext'
import { TapGestureRecognizer, Text, View } from 'nitro-ui-renderer'
import { useTheme } from '../theme'

export interface CollapsibleBlockProps {
  title: string
  subtitle?: string
  statusColor?: number
  /** Optional leading element (e.g. a native thinking-orb) before the title. */
  leading?: ReactNode
  /**
   * Body text. Pass a function to defer expensive formatting (tool body
   * normalization, `JSON.stringify`, …) until the block is actually open.
   */
  content: string | (() => string)
  monospace?: boolean
  defaultOpen?: boolean
  open?: boolean
  onToggle?: () => void
}

function CollapsibleBlockImpl({
  title,
  subtitle,
  statusColor,
  leading,
  content,
  monospace = false,
  defaultOpen = false,
  open: controlledOpen,
  onToggle,
}: CollapsibleBlockProps) {
  const { colors } = useTheme()
  const [uncontrolledOpen, setUncontrolledOpen] = useState(defaultOpen)
  const isOpen = controlledOpen !== undefined ? controlledOpen : uncontrolledOpen

  // Keep the latest callback in a ref so an inline `onToggle` never recreates
  // the native gesture recognizer.
  const onToggleRef = useRef(onToggle)
  onToggleRef.current = onToggle

  const toggleTap = useMemo(() => {
    const gesture = new TapGestureRecognizer()
    gesture.onTap = () => {
      if (onToggleRef.current) {
        onToggleRef.current()
      } else {
        setUncontrolledOpen((prev) => !prev)
      }
    }
    return [gesture]
  }, [])

  // Only pay for deferred/expensive content generation while the block is open.
  const resolvedContent = isOpen ? (typeof content === 'function' ? content() : content) : ''

  return (
    <View
      layout={{ marginBottom: 8, borderWidth: 1, overflow: 'hidden' }}
      style={{
        background: colors.toolSurface,
        borderColor: colors.border,
        cornerRadius: 12,
      }}
    >
      <View
        layout={{
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'space-between',
          paddingHorizontal: 12,
          paddingVertical: 10,
          gap: 8,
        }}
        gestureRecognizers={toggleTap}
      >
        <View layout={{ flexDirection: 'row', alignItems: 'center', flex: 1, gap: 6 }}>
          {leading ? leading : null}
          {/* The leading orb/icon already carries the state; keep the dot only without one. */}
          {statusColor !== undefined && !leading ? (
            <View
              layout={{ width: 8, height: 8 }}
              style={{ background: statusColor, cornerRadius: 4 }}
            />
          ) : null}
          <Text
            fontSize={13}
            fontWeight="semibold"
            color={colors.text}
            numberOfLines={1}
            iosRenderer="core-text"
            layout={{ flex: 1 }}
          >
            {title}
          </Text>
          {subtitle ? (
            <Text fontSize={12} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              {subtitle}
            </Text>
          ) : null}
        </View>
        <Text fontSize={12} fontWeight="medium" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
          {isOpen ? 'Hide' : 'Show'}
        </Text>
      </View>

      {isOpen ? (
        <View>
          <View layout={{ height: 1 }} style={{ background: colors.border }} />
          <View
            layout={{
              paddingHorizontal: 12,
              paddingTop: 8,
              paddingBottom: 12,
            }}
          >
            <SelectableText
              fontSize={13}
              lineHeight={18}
              color={colors.textMuted}
              monospace={monospace}
            >
              {resolvedContent.length > 0 ? resolvedContent : '(empty)'}
            </SelectableText>
          </View>
        </View>
      ) : null}
    </View>
  )
}

export const CollapsibleBlock = memo(CollapsibleBlockImpl)
