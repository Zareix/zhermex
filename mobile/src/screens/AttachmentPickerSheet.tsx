import { useMemo } from 'react'
import { useNavigation, type StackNavigationProp } from 'nitro-ui-navigation'
import { ScrollView, ScrollViewContent, TapGestureRecognizer, Text, View, useSafeAreaInsets } from 'nitro-ui-renderer'
import { attachmentBridge, attachmentPicker } from '../lib/attachments'
import { useTheme } from '../theme'

/**
 * Attachment source picker (issue #28). Choosing a row pops this modal first
 * and emits the action through the bridge; ChatScreen then opens the native
 * PHPicker / document picker ~250ms later so UIKit is not asked to present a
 * full-screen picker on top of a still-dismissing sheet.
 */
export function AttachmentPickerSheet({ route }: { route: { params: { supportsVision?: boolean | null; hasVisionFallback?: boolean } } }) {
  const insets = useSafeAreaInsets()
  const { colors } = useTheme()
  const navigation = useNavigation<StackNavigationProp<import('../navigation/types').ChatStackParamList>>()

  const { supportsVision, hasVisionFallback } = route.params ?? {}
  const visionBlocked = supportsVision === false && !hasVisionFallback
  const hasClipboardAttachment = attachmentPicker.hasClipboardAttachment()

  const pickImagesTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => {
      navigation.goBack()
      setTimeout(() => attachmentBridge.emitAction('pick_images'), 250)
    }
    return [tap]
  }, [navigation])

  const pickFilesTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => {
      navigation.goBack()
      setTimeout(() => attachmentBridge.emitAction('pick_files'), 250)
    }
    return [tap]
  }, [navigation])

  const pasteTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => {
      navigation.goBack()
      setTimeout(() => attachmentBridge.emitAction('paste_clipboard'), 250)
    }
    return [tap]
  }, [navigation])

  const rows: Array<{
    key: string
    title: string
    subtitle: string
    highlight: boolean
    disabled: boolean
    gestures: Array<TapGestureRecognizer>
  }> = [
    {
      key: 'photos',
      title: 'Photo Library',
      subtitle: visionBlocked ? 'Current model does not support images' : 'Attach images for the model to see',
      highlight: false,
      disabled: visionBlocked,
      gestures: pickImagesTap,
    },
    {
      key: 'files',
      title: 'Choose Files',
      subtitle: 'Documents of any type',
      highlight: false,
      disabled: false,
      gestures: pickFilesTap,
    },
    {
      key: 'paste',
      title: 'Paste from Clipboard',
      subtitle: hasClipboardAttachment ? 'Image or file found in clipboard' : 'Nothing attached in the clipboard',
      highlight: hasClipboardAttachment,
      disabled: false,
      gestures: pasteTap,
    },
  ]

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <ScrollView layout={{ flex: 1 }} contentInsetAdjustmentBehavior="never">
        <ScrollViewContent
          layout={{
            paddingTop: 22,
            paddingHorizontal: 20,
            paddingBottom: insets.bottom + 24,
          }}
        >
          <Text fontSize={22} fontWeight="bold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
            Add attachments
          </Text>

          <View layout={{ marginTop: 16, gap: 10 }}>
            {rows.map((row) => (
              <View
                key={row.key}
                layout={{
                  paddingHorizontal: 14,
                  paddingVertical: 12,
                  borderWidth: 1,
                }}
                style={{
                  background: row.highlight ? colors.surfaceMuted : colors.surface,
                  borderColor: row.highlight ? colors.accent : colors.border,
                  cornerRadius: 12,
                  opacity: row.disabled ? 0.45 : 1,
                }}
                gestureRecognizers={row.disabled ? [] : row.gestures}
              >
                <Text fontSize={15} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
                  {row.title}
                </Text>
                <Text fontSize={12} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text" layout={{ marginTop: 2 }}>
                  {row.subtitle}
                </Text>
              </View>
            ))}
          </View>
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
