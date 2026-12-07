import { useMemo } from 'react'
import { useNavigation, type StackNavigationProp } from 'nitro-ui-navigation'
import { Image, TapGestureRecognizer, Text, View, useSafeAreaInsets } from 'nitro-ui-renderer'
import { formatBytes, getLocalImageLoader, getRemoteAttachmentLoader } from '../lib/attachments'
import type { ChatStackParamList } from '../navigation/types'
import { useTheme } from '../theme'

/**
 * Full-size preview of an attachment tapped in the chat timeline (issue #28).
 * Images render with `contain`; non-image taps are never routed here.
 */
export function AttachmentPreviewSheet({
  route,
}: {
  route: { params: ChatStackParamList['AttachmentPreview'] }
}) {
  const insets = useSafeAreaInsets()
  const { colors } = useTheme()
  const navigation = useNavigation<StackNavigationProp<ChatStackParamList>>()
  const { id, localPath, filename, mimeType, sizeBytes } = route.params

  const loader = useMemo(() => {
    if (localPath) return getLocalImageLoader(localPath)
    if (id) return getRemoteAttachmentLoader(id)
    return null
  }, [id, localPath])

  const closeTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => {
      navigation.goBack()
    }
    return [tap]
  }, [navigation])

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <View
        layout={{
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'space-between',
          paddingTop: insets.top + 8,
          paddingHorizontal: 16,
          paddingBottom: 10,
          gap: 10,
        }}
      >
        <View layout={{ flexShrink: 1 }}>
          <Text fontSize={15} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
            {filename}
          </Text>
          <Text fontSize={12} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text" layout={{ marginTop: 2 }}>
            {mimeType}
            {sizeBytes > 0 ? ` · ${formatBytes(sizeBytes)}` : ''}
          </Text>
        </View>
        <View
          layout={{ paddingHorizontal: 14, paddingVertical: 8 }}
          style={{
            background: colors.surfaceMuted,
            cornerRadius: 14,
          }}
          gestureRecognizers={closeTap}
        >
          <Text fontSize={14} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
            Close
          </Text>
        </View>
      </View>

      <View layout={{ flex: 1, margin: 16 }}>
        {loader ? (
          <Image
            image={loader}
            resizeMode="contain"
            recyclingKey={localPath ?? id}
            layout={{ flex: 1 }}
          />
        ) : (
          <View layout={{ flex: 1, alignItems: 'center', justifyContent: 'center' }}>
            <Text fontSize={14} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              Preview unavailable
            </Text>
          </View>
        )}
      </View>
    </View>
  )
}
