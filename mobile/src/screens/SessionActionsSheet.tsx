import { useCallback, useState } from 'react'
import { useNavigation, type StackNavigationProp } from 'nitro-ui-navigation'
import {
  Keyboard,
  ScrollView,
  ScrollViewContent,
  Text,
  TextInput,
  useKeyboardInset,
  useSafeAreaInsets,
  View,
} from 'nitro-ui-renderer'
import { formatNetworkError, zhermexApi } from '../api/client'
import { GlassButton } from '../components/GlassButton'
import type { ChatStackParamList } from '../navigation/types'
import { settingsStorage } from '../storage'
import { useTheme } from '../theme'

interface SessionActionsSheetProps {
  route: {
    params: ChatStackParamList['SessionActions']
  }
}

export function SessionActionsSheet({ route }: SessionActionsSheetProps) {
  const { sessionId, title: initialTitle, fromChat = false } = route.params
  const insets = useSafeAreaInsets()
  const keyboardInset = useKeyboardInset()
  const { colors } = useTheme()
  const navigation = useNavigation<StackNavigationProp<ChatStackParamList>>()

  const [title, setTitle] = useState(initialTitle)
  const [saving, setSaving] = useState(false)
  const [compacting, setCompacting] = useState(false)
  const [confirmDelete, setConfirmDelete] = useState(false)
  const [deleting, setDeleting] = useState(false)
  const [feedback, setFeedback] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  const handleRename = useCallback(async () => {
    const trimmed = title.trim()
    if (trimmed.length === 0) {
      setError('Title cannot be empty.')
      return
    }
    await Keyboard.dismiss()
    setSaving(true)
    setError(null)
    try {
      await zhermexApi.updateSession(sessionId, { title: trimmed })
      navigation.goBack()
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setSaving(false)
    }
  }, [navigation, sessionId, title])

  const handleCompact = useCallback(async () => {
    setCompacting(true)
    setError(null)
    setFeedback(null)
    try {
      const res = await zhermexApi.compactSession(sessionId)
      if (res.compacted) {
        setFeedback(`Compacted ${res.compacted_messages} messages into summary.`)
      } else {
        setFeedback('Session is already concise — nothing to compact.')
      }
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setCompacting(false)
    }
  }, [sessionId])

  const handleDelete = useCallback(async () => {
    if (!confirmDelete) {
      setConfirmDelete(true)
      return
    }
    setDeleting(true)
    setError(null)
    try {
      await zhermexApi.deleteSession(sessionId)
      settingsStorage.clearSessionSeq(sessionId)
      if (fromChat) {
        navigation.popToTop()
      } else {
        navigation.goBack()
      }
    } catch (err) {
      setError(formatNetworkError(err))
      setDeleting(false)
    }
  }, [confirmDelete, fromChat, navigation, sessionId])

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <ScrollView layout={{ flex: 1 }} contentInsetAdjustmentBehavior="never">
        <ScrollViewContent
          layout={{
            paddingTop: 22,
            paddingHorizontal: 20,
            paddingBottom: insets.bottom + keyboardInset + 24,
          }}
        >
          <Text fontSize={22} fontWeight="bold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
            Session options
          </Text>

          <View
            layout={{ marginTop: 18, padding: 14, borderWidth: 1 }}
            style={{
              background: colors.surface,
              borderColor: colors.border,
              cornerRadius: 14,
            }}
          >
            <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              RENAME SESSION
            </Text>
            <TextInput
              defaultValue={initialTitle}
              placeholder="Session title"
              layout={{ marginTop: 8, paddingHorizontal: 12, height: 42, borderWidth: 1 }}
              style={{
                background: colors.surfaceMuted,
                borderColor: colors.border,
                cornerRadius: 10,
              }}
              onTextChanged={(c) => setTitle(c.text)}
            />
            <View layout={{ marginTop: 12 }}>
              <GlassButton
                label={saving ? 'Saving…' : 'Save title'}
                variant="primary"
                compact
                fullWidth
                disabled={saving}
                onPress={() => void handleRename()}
              />
            </View>
          </View>

          <View layout={{ marginTop: 14, gap: 10 }}>
            <GlassButton
              label={compacting ? 'Compacting context…' : 'Compact old messages'}
              fullWidth
              disabled={compacting}
              onPress={() => void handleCompact()}
            />

            <GlassButton
              label={
                deleting
                  ? 'Deleting…'
                  : confirmDelete
                    ? 'Tap again to confirm delete'
                    : 'Delete session'
              }
              variant="destructive"
              fullWidth
              disabled={deleting}
              onPress={() => void handleDelete()}
            />
          </View>

          {feedback ? (
            <Text fontSize={13} color={colors.success} iosRenderer="label" layout={{ marginTop: 14 }}>
              {feedback}
            </Text>
          ) : null}

          {error ? (
            <Text fontSize={13} color={colors.error} iosRenderer="label" layout={{ marginTop: 14 }}>
              {error}
            </Text>
          ) : null}
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
