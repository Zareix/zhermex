import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  Keyboard,
  ScrollView,
  ScrollViewContent,
  TapGestureRecognizer,
  Text,
  TextInput,
  useKeyboardInset,
  useSafeAreaInsets,
  View,
} from 'nitro-ui-renderer'
import { formatNetworkError, zhermexApi } from '../api/client'
import type { MemoryResponse, MemoryTarget } from '../api/types'
import { GlassButton } from '../components/GlassButton'
import { useAuth } from '../context/AuthContext'
import { useTheme } from '../theme'

const TARGETS: { id: MemoryTarget; label: string }[] = [
  { id: 'memory', label: 'MEMORY.md' },
  { id: 'user', label: 'USER.md' },
  { id: 'soul', label: 'SOUL.md' },
]

function TargetSegment({
  label,
  selected,
  onPress,
}: {
  label: string
  selected: boolean
  onPress: () => void
}) {
  const { colors } = useTheme()
  const tap = useMemo(() => {
    const g = new TapGestureRecognizer()
    g.onTap = onPress
    return [g]
  }, [onPress])

  return (
    <View
      layout={{ flex: 1, paddingVertical: 8, alignItems: 'center' }}
      style={{
        background: selected ? colors.surface : undefined,
        cornerRadius: 9,
      }}
      gestureRecognizers={tap}
    >
      <Text
        fontSize={13}
        fontWeight={selected ? 'semibold' : 'medium'}
        color={selected ? colors.text : colors.textMuted}
        numberOfLines={1}
        iosRenderer="core-text"
      >
        {label}
      </Text>
    </View>
  )
}

export function MemoryScreen() {
  const insets = useSafeAreaInsets()
  const keyboardInset = useKeyboardInset()
  const { colors } = useTheme()
  const { profileVersion } = useAuth()

  const [target, setTarget] = useState<MemoryTarget>('memory')
  const [record, setRecord] = useState<MemoryResponse | null>(null)
  const [content, setContent] = useState('')
  const [loadedTarget, setLoadedTarget] = useState<MemoryTarget | null>(null)
  const [editorRevision, setEditorRevision] = useState(0)
  const [loading, setLoading] = useState(true)
  const [saving, setSaving] = useState(false)
  const [savedMsg, setSavedMsg] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  // Out-of-order tab loads must never leave another file's text in the editor.
  const loadSeqRef = useRef(0)

  const loadTarget = useCallback(async (nextTarget: MemoryTarget) => {
    const requestId = ++loadSeqRef.current
    setLoading(true)
    setSavedMsg(null)
    setError(null)
    try {
      const res = await zhermexApi.getMemory(nextTarget)
      if (requestId !== loadSeqRef.current) return
      setRecord(res)
      setContent(res.content)
      setLoadedTarget(nextTarget)
      setEditorRevision((r) => r + 1)
    } catch (err) {
      if (requestId !== loadSeqRef.current) return
      setError(formatNetworkError(err))
    } finally {
      if (requestId === loadSeqRef.current) {
        setLoading(false)
      }
    }
  }, [])

  useEffect(() => {
    void loadTarget(target)
  }, [loadTarget, profileVersion, target])

  const handleSave = useCallback(async () => {
    await Keyboard.dismiss()
    setSaving(true)
    setSavedMsg(null)
    setError(null)
    try {
      const updated = await zhermexApi.putMemory(target, content)
      setRecord(updated)
      setSavedMsg(`Saved ${target.toUpperCase()}.md (${updated.chars} chars).`)
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setSaving(false)
    }
  }, [content, target])

  const recommended = record?.recommended_chars ?? 4000
  const currentChars = content.length
  const overBudget = currentChars > recommended

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <ScrollView layout={{ flex: 1 }} contentInsetAdjustmentBehavior="automatic">
        <ScrollViewContent
          layout={{
            paddingHorizontal: 16,
            paddingTop: 12,
            paddingBottom: insets.bottom + keyboardInset + 96,
            gap: 14,
          }}
        >
          <View
            layout={{ flexDirection: 'row', padding: 4, borderWidth: 1 }}
            style={{
              background: colors.surfaceMuted,
              borderColor: colors.border,
              cornerRadius: 12,
            }}
          >
            {TARGETS.map((t) => (
              <TargetSegment
                key={t.id}
                label={t.label}
                selected={target === t.id}
                onPress={() => setTarget(t.id)}
              />
            ))}
          </View>

          <View
            layout={{
              flexDirection: 'row',
              alignItems: 'center',
              justifyContent: 'space-between',
            }}
          >
            <Text fontSize={12} color={overBudget ? colors.warning : colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              {`${currentChars} / ${recommended} recommended chars`}
            </Text>
            <GlassButton
              label={saving ? 'Saving…' : 'Save'}
              compact
              variant="primary"
              disabled={loading || saving || loadedTarget !== target}
              onPress={() => void handleSave()}
            />
          </View>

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
              Loading…
            </Text>
          ) : (
            <TextInput
              key={`${target}-${editorRevision}`}
              multiline
              defaultValue={content}
              placeholder={`Write ${target.toUpperCase()}.md content…`}
              layout={{
                height: 360,
                padding: 12,
                borderWidth: 1,
              }}
              style={{
                background: colors.surface,
                borderColor: colors.border,
                cornerRadius: 14,
              }}
              onTextChanged={(c) => setContent(c.text)}
            />
          )}
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
