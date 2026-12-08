import { useCallback, useEffect, useMemo, useState } from 'react'
import { useNavigation, type StackNavigationProp } from 'nitro-ui-navigation'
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
import type { CronKind, CronNotifyPolicy, CronPayload } from '../api/types'
import { GlassButton } from '../components/GlassButton'
import type { CronsStackParamList } from '../navigation/types'
import { useTheme } from '../theme'

interface CronEditorSheetProps {
  route: {
    params?: CronsStackParamList['CronEditor']
  }
}

const NOTIFY_POLICIES: CronNotifyPolicy[] = ['never', 'on_error', 'on_output', 'always']

function PolicyPill({
  policy,
  selected,
  onSelect,
}: {
  policy: CronNotifyPolicy
  selected: boolean
  onSelect: (p: CronNotifyPolicy) => void
}) {
  const { colors } = useTheme()
  const tap = useMemo(() => {
    const g = new TapGestureRecognizer()
    g.onTap = () => onSelect(policy)
    return [g]
  }, [onSelect, policy])

  return (
    <View
      layout={{ paddingHorizontal: 10, paddingVertical: 7, borderWidth: 1 }}
      style={{
        background: selected ? colors.accent : colors.surfaceMuted,
        borderColor: selected ? colors.accent : colors.border,
        cornerRadius: 10,
      }}
      gestureRecognizers={tap}
    >
      <Text
        fontSize={12}
        fontWeight="semibold"
        color={selected ? colors.accentText : colors.textMuted}
        numberOfLines={1}
        iosRenderer="core-text"
      >
        {policy}
      </Text>
    </View>
  )
}

export function CronEditorSheet({ route }: CronEditorSheetProps) {
  const cronId = route.params?.cronId
  const isEditing = Boolean(cronId)
  const insets = useSafeAreaInsets()
  const keyboardInset = useKeyboardInset()
  const { colors } = useTheme()
  const navigation = useNavigation<StackNavigationProp<CronsStackParamList>>()

  const [loaded, setLoaded] = useState(!isEditing)
  const [name, setName] = useState('')
  const [schedule, setSchedule] = useState('0 9 * * *')
  const [timezone, setTimezone] = useState('Europe/Paris')
  const [kind, setKind] = useState<CronKind>('prompt')
  const [prompt, setPrompt] = useState('')
  const [preflight, setPreflight] = useState('')
  const [command, setCommand] = useState('')
  const [cwd, setCwd] = useState('')
  const [notifyPolicy, setNotifyPolicy] = useState<CronNotifyPolicy>('on_error')
  const [notifyGroup, setNotifyGroup] = useState('')
  const [enabled, setEnabled] = useState(true)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!cronId) return
    let active = true
    void zhermexApi
      .getCron(cronId)
      .then(({ cron }) => {
        if (!active) return
        setName(cron.name)
        setSchedule(cron.schedule)
        setTimezone(cron.timezone)
        setKind(cron.kind)
        setNotifyPolicy(cron.notify_policy)
        setNotifyGroup(cron.notify_group ?? '')
        setEnabled(cron.enabled)
        if (cron.payload.kind === 'prompt') {
          setPrompt(cron.payload.prompt)
          setPreflight(cron.payload.preflight ?? '')
        } else {
          setCommand(cron.payload.command)
          setCwd(cron.payload.cwd ?? '')
        }
        setLoaded(true)
      })
      .catch((err) => {
        if (active) {
          setError(formatNetworkError(err))
          setLoaded(true)
        }
      })
    return () => {
      active = false
    }
  }, [cronId])

  const selectPromptTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => setKind('prompt')
    return [tap]
  }, [])

  const selectScriptTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => setKind('script')
    return [tap]
  }, [])

  const handleSave = useCallback(async () => {
    await Keyboard.dismiss()
    const cleanName = name.trim()
    const cleanSchedule = schedule.trim()
    if (cleanName.length === 0 || cleanSchedule.length === 0) {
      setError('Name and cron schedule are required.')
      return
    }

    let payload: CronPayload
    if (kind === 'prompt') {
      if (prompt.trim().length === 0) {
        setError('Prompt text is required.')
        return
      }
      payload = {
        kind: 'prompt',
        prompt: prompt.trim(),
        skills: [],
        preflight: preflight.trim().length > 0 ? preflight.trim() : null,
        model_override: null,
      }
    } else {
      if (command.trim().length === 0) {
        setError('Shell command is required.')
        return
      }
      payload = {
        kind: 'script',
        command: command.trim(),
        cwd: cwd.trim().length > 0 ? cwd.trim() : null,
      }
    }

    setSaving(true)
    setError(null)
    try {
      const body = {
        name: cleanName,
        enabled,
        schedule: cleanSchedule,
        timezone: timezone.trim() || 'UTC',
        payload,
        notify_policy: notifyPolicy,
        notify_group: notifyGroup.trim().length > 0 ? notifyGroup.trim() : null,
      }
      if (cronId) {
        await zhermexApi.updateCron(cronId, body)
      } else {
        await zhermexApi.createCron(body)
      }
      navigation.goBack()
    } catch (err) {
      setError(formatNetworkError(err))
      setSaving(false)
    }
  }, [command, cronId, cwd, enabled, kind, name, navigation, notifyGroup, notifyPolicy, preflight, prompt, schedule, timezone])

  if (!loaded) {
    return (
      <View
        layout={{ flex: 1, justifyContent: 'center', alignItems: 'center' }}
        style={{ background: colors.background }}
      >
        <Text fontSize={14} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
          Loading cron…
        </Text>
      </View>
    )
  }

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <ScrollView layout={{ flex: 1 }} contentInsetAdjustmentBehavior="never">
        <ScrollViewContent
          layout={{
            paddingTop: 22,
            paddingHorizontal: 18,
            paddingBottom: insets.bottom + keyboardInset + 32,
            gap: 14,
          }}
        >
          <Text fontSize={22} fontWeight="bold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
            {isEditing ? 'Edit cron' : 'New cron'}
          </Text>

          <View
            layout={{ padding: 14, borderWidth: 1, gap: 12 }}
            style={{
              background: colors.surface,
              borderColor: colors.border,
              cornerRadius: 14,
            }}
          >
            <View>
              <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                NAME
              </Text>
              <TextInput
                defaultValue={name}
                placeholder="Morning digest"
                layout={{ marginTop: 6, paddingHorizontal: 12, height: 42, borderWidth: 1 }}
                style={{
                  background: colors.surfaceMuted,
                  borderColor: colors.border,
                  cornerRadius: 10,
                }}
                onTextChanged={(c) => setName(c.text)}
              />
            </View>

            <View layout={{ flexDirection: 'row', gap: 10 }}>
              <View layout={{ flex: 1 }}>
                <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  SCHEDULE
                </Text>
                <TextInput
                  defaultValue={schedule}
                  placeholder="0 9 * * *"
                  layout={{ marginTop: 6, paddingHorizontal: 12, height: 42, borderWidth: 1 }}
                  style={{
                    background: colors.surfaceMuted,
                    borderColor: colors.border,
                    cornerRadius: 10,
                  }}
                  onTextChanged={(c) => setSchedule(c.text)}
                />
              </View>
              <View layout={{ flex: 1 }}>
                <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  TIMEZONE
                </Text>
                <TextInput
                  defaultValue={timezone}
                  placeholder="Europe/Paris"
                  layout={{ marginTop: 6, paddingHorizontal: 12, height: 42, borderWidth: 1 }}
                  style={{
                    background: colors.surfaceMuted,
                    borderColor: colors.border,
                    cornerRadius: 10,
                  }}
                  onTextChanged={(c) => setTimezone(c.text)}
                />
              </View>
            </View>

            <View
              layout={{ flexDirection: 'row', padding: 4, borderWidth: 1 }}
              style={{
                background: colors.surfaceMuted,
                borderColor: colors.border,
                cornerRadius: 12,
              }}
            >
              <View
                layout={{ flex: 1, paddingVertical: 8, alignItems: 'center' }}
                style={{
                  background: kind === 'prompt' ? colors.surface : undefined,
                  cornerRadius: 9,
                }}
                gestureRecognizers={selectPromptTap}
              >
                <Text
                  fontSize={14}
                  fontWeight={kind === 'prompt' ? 'semibold' : 'medium'}
                  color={kind === 'prompt' ? colors.text : colors.textMuted}
                  numberOfLines={1}
                  iosRenderer="core-text"
                >
                  Prompt (Agent)
                </Text>
              </View>
              <View
                layout={{ flex: 1, paddingVertical: 8, alignItems: 'center' }}
                style={{
                  background: kind === 'script' ? colors.surface : undefined,
                  cornerRadius: 9,
                }}
                gestureRecognizers={selectScriptTap}
              >
                <Text
                  fontSize={14}
                  fontWeight={kind === 'script' ? 'semibold' : 'medium'}
                  color={kind === 'script' ? colors.text : colors.textMuted}
                  numberOfLines={1}
                  iosRenderer="core-text"
                >
                  Script (0 token)
                </Text>
              </View>
            </View>

            {kind === 'prompt' ? (
              <View layout={{ gap: 10 }}>
                <View>
                  <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                    PROMPT
                  </Text>
                  <TextInput
                    key="cron-prompt"
                    multiline
                    defaultValue={prompt}
                    placeholder="Summarize today's reminders…"
                    layout={{ marginTop: 6, padding: 10, height: 100, borderWidth: 1 }}
                    style={{
                      background: colors.surfaceMuted,
                      borderColor: colors.border,
                      cornerRadius: 10,
                    }}
                    onTextChanged={(c) => setPrompt(c.text)}
                  />
                </View>
                <View>
                  <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                    PREFLIGHT COMMAND (OPTIONAL)
                  </Text>
                  <TextInput
                    key="cron-preflight"
                    defaultValue={preflight}
                    placeholder="Exit 0 to run, non-zero to skip"
                    layout={{ marginTop: 6, paddingHorizontal: 12, height: 42, borderWidth: 1 }}
                    style={{
                      background: colors.surfaceMuted,
                      borderColor: colors.border,
                      cornerRadius: 10,
                    }}
                    onTextChanged={(c) => setPreflight(c.text)}
                  />
                </View>
              </View>
            ) : (
              <View layout={{ gap: 10 }}>
                <View>
                  <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                    SHELL COMMAND
                  </Text>
                  <TextInput
                    key="cron-command"
                    multiline
                    defaultValue={command}
                    placeholder="echo 'hello'"
                    layout={{ marginTop: 6, padding: 10, height: 90, borderWidth: 1 }}
                    style={{
                      background: colors.surfaceMuted,
                      borderColor: colors.border,
                      cornerRadius: 10,
                    }}
                    onTextChanged={(c) => setCommand(c.text)}
                  />
                </View>
                <View>
                  <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                    WORKING DIRECTORY (OPTIONAL)
                  </Text>
                  <TextInput
                    key="cron-cwd"
                    defaultValue={cwd}
                    placeholder="workspace"
                    layout={{ marginTop: 6, paddingHorizontal: 12, height: 42, borderWidth: 1 }}
                    style={{
                      background: colors.surfaceMuted,
                      borderColor: colors.border,
                      cornerRadius: 10,
                    }}
                    onTextChanged={(c) => setCwd(c.text)}
                  />
                </View>
              </View>
            )}

            <View>
              <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                NOTIFY POLICY
              </Text>
              <View layout={{ flexDirection: 'row', flexWrap: 'wrap', gap: 8, marginTop: 8 }}>
                {NOTIFY_POLICIES.map((p) => (
                  <PolicyPill
                    key={p}
                    policy={p}
                    selected={notifyPolicy === p}
                    onSelect={setNotifyPolicy}
                  />
                ))}
              </View>
            </View>

            <View>
              <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                NOTIFICATION GROUP (OPTIONAL)
              </Text>
              <TextInput
                defaultValue={notifyGroup}
                placeholder="Zhermex Crons"
                layout={{ marginTop: 6, paddingHorizontal: 12, height: 42, borderWidth: 1 }}
                style={{
                  background: colors.surfaceMuted,
                  borderColor: colors.border,
                  cornerRadius: 10,
                }}
                onTextChanged={(c) => setNotifyGroup(c.text)}
              />
            </View>
          </View>

          {error ? (
            <Text fontSize={13} color={colors.error} iosRenderer="label">
              {error}
            </Text>
          ) : null}

          <GlassButton
            label={saving ? 'Saving…' : isEditing ? 'Save changes' : 'Create cron'}
            variant="primary"
            fullWidth
            disabled={saving}
            onPress={() => void handleSave()}
          />
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
