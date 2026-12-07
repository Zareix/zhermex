import { useCallback, useEffect, useState } from 'react'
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
import type { SettingsStackParamList } from '../navigation/types'
import { useTheme } from '../theme'

interface SkillEditorScreenProps {
  route: {
    params?: SettingsStackParamList['SkillEditor']
  }
}

const DEFAULT_TEMPLATE = `---
name: my-skill
description: Describe when the agent should use this skill.
---

# Instructions

Add clear step-by-step instructions here.
`

export function SkillEditorScreen({ route }: SkillEditorScreenProps) {
  const existingSlug = route.params?.slug
  const isNew = !existingSlug
  const insets = useSafeAreaInsets()
  const keyboardInset = useKeyboardInset()
  const { colors } = useTheme()
  const navigation = useNavigation<StackNavigationProp<SettingsStackParamList>>()

  const [slug, setSlug] = useState(existingSlug ?? '')
  const [content, setContent] = useState(isNew ? DEFAULT_TEMPLATE : '')
  const [files, setFiles] = useState<string[]>([])
  const [editorRevision, setEditorRevision] = useState(0)
  const [loaded, setLoaded] = useState(isNew)
  const [loading, setLoading] = useState(!isNew)
  const [saving, setSaving] = useState(false)
  const [confirmDelete, setConfirmDelete] = useState(false)
  const [savedMsg, setSavedMsg] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!existingSlug) return
    let active = true
    void zhermexApi
      .getSkill(existingSlug)
      .then((detail) => {
        if (!active) return
        setContent(detail.content)
        setFiles(detail.files)
        setEditorRevision((r) => r + 1)
        setLoaded(true)
        navigation.setOptions({ title: detail.name || detail.slug })
      })
      .catch((err) => {
        if (active) setError(formatNetworkError(err))
      })
      .finally(() => {
        if (active) setLoading(false)
      })
    return () => {
      active = false
    }
  }, [existingSlug, navigation])

  const handleSave = useCallback(async () => {
    const targetSlug = (existingSlug ?? slug).trim().toLowerCase()
    if (targetSlug.length === 0) {
      setError('Skill slug is required (e.g. daily-summary).')
      return
    }
    await Keyboard.dismiss()
    setSaving(true)
    setSavedMsg(null)
    setError(null)
    try {
      const updated = await zhermexApi.putSkill(targetSlug, content)
      setSavedMsg(`Saved skill "${updated.slug}".`)
      if (isNew) {
        navigation.goBack()
      }
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setSaving(false)
    }
  }, [content, existingSlug, isNew, navigation, slug])

  const handleDelete = useCallback(async () => {
    if (!existingSlug) return
    if (!confirmDelete) {
      setConfirmDelete(true)
      return
    }
    setSaving(true)
    setError(null)
    try {
      await zhermexApi.deleteSkill(existingSlug)
      navigation.goBack()
    } catch (err) {
      setError(formatNetworkError(err))
      setSaving(false)
    }
  }, [confirmDelete, existingSlug, navigation])

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <ScrollView layout={{ flex: 1 }} contentInsetAdjustmentBehavior="automatic">
        <ScrollViewContent
          layout={{
            paddingHorizontal: 16,
            paddingTop: 14,
            paddingBottom: insets.bottom + keyboardInset + 96,
            gap: 14,
          }}
        >
          {isNew ? (
            <View>
              <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                SKILL SLUG
              </Text>
              <TextInput
                defaultValue={slug}
                placeholder="daily-summary"
                layout={{ marginTop: 6, paddingHorizontal: 12, height: 42, borderWidth: 1 }}
                style={{
                  background: colors.surface,
                  borderColor: colors.border,
                  cornerRadius: 10,
                }}
                onTextChanged={(c) => setSlug(c.text)}
              />
            </View>
          ) : null}

          {files.length > 0 ? (
            <Text fontSize={12} color={colors.textMuted} iosRenderer="label">
              {`Files: ${files.join(', ')}`}
            </Text>
          ) : null}

          {savedMsg ? (
            <Text fontSize={13} color={colors.success} iosRenderer="label">
              {savedMsg}
            </Text>
          ) : null}

          {error ? (
            <Text fontSize={13} color={colors.error} iosRenderer="label">
              {error}
            </Text>
          ) : null}

          {loading ? (
            <Text fontSize={14} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              Loading SKILL.md…
            </Text>
          ) : (
            <TextInput
              key={`skill-${editorRevision}`}
              multiline
              defaultValue={content}
              placeholder="SKILL.md content…"
              layout={{ height: 340, padding: 12, borderWidth: 1 }}
              style={{
                background: colors.surface,
                borderColor: colors.border,
                cornerRadius: 14,
              }}
              onTextChanged={(c) => setContent(c.text)}
            />
          )}

          <View layout={{ flexDirection: 'row', gap: 10 }}>
            <View layout={{ flex: 1 }}>
              <GlassButton
                label={saving ? 'Saving…' : 'Save SKILL.md'}
                variant="primary"
                fullWidth
                disabled={!loaded || loading || saving}
                onPress={() => void handleSave()}
              />
            </View>
            {!isNew ? (
              <View layout={{ flex: 1 }}>
                <GlassButton
                  label={confirmDelete ? 'Confirm delete' : 'Delete'}
                  variant="destructive"
                  fullWidth
                  disabled={saving}
                  onPress={() => void handleDelete()}
                />
              </View>
            ) : null}
          </View>
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
