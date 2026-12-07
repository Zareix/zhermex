import { useCallback, useEffect, useMemo, useState } from 'react'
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
import { GlassButton } from '../components/GlassButton'
import { useAuth } from '../context/AuthContext'
import { useTheme } from '../theme'

type ConfigScope = 'profile' | 'global'

export function ConfigYamlScreen() {
  const insets = useSafeAreaInsets()
  const keyboardInset = useKeyboardInset()
  const { colors } = useTheme()
  const { profileVersion } = useAuth()

  const [scope, setScope] = useState<ConfigScope>('profile')
  const [profileYaml, setProfileYaml] = useState('')
  const [globalYaml, setGlobalYaml] = useState('')
  const [revision, setRevision] = useState(0)
  const [loaded, setLoaded] = useState(false)
  const [loading, setLoading] = useState(true)
  const [saving, setSaving] = useState(false)
  const [flash, setFlash] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  const loadConfig = useCallback(async () => {
    setLoading(true)
    setLoaded(false)
    setError(null)
    try {
      const res = await zhermexApi.getConfig()
      setProfileYaml(res.profile_yaml)
      setGlobalYaml(res.global_yaml)
      setRevision((r) => r + 1)
      setLoaded(true)
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => {
    void loadConfig()
  }, [loadConfig, profileVersion])

  const selectProfileTap = useMemo(() => {
    const g = new TapGestureRecognizer()
    g.onTap = () => {
      setScope('profile')
      setFlash(null)
      setError(null)
    }
    return [g]
  }, [])

  const selectGlobalTap = useMemo(() => {
    const g = new TapGestureRecognizer()
    g.onTap = () => {
      setScope('global')
      setFlash(null)
      setError(null)
    }
    return [g]
  }, [])

  const activeYaml = scope === 'profile' ? profileYaml : globalYaml

  const handleSave = useCallback(async () => {
    await Keyboard.dismiss()
    setSaving(true)
    setFlash(null)
    setError(null)
    try {
      const updated = await zhermexApi.putConfigYaml(scope, activeYaml)
      setProfileYaml(updated.profile_yaml)
      setGlobalYaml(updated.global_yaml)
      setRevision((r) => r + 1)
      setFlash(`Saved & validated ${scope === 'profile' ? 'profile.yaml' : 'config.yaml'}.`)
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setSaving(false)
    }
  }, [activeYaml, scope])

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
            <View
              layout={{ flex: 1, paddingVertical: 8, alignItems: 'center' }}
              style={{
                background: scope === 'profile' ? colors.surface : undefined,
                cornerRadius: 9,
              }}
              gestureRecognizers={selectProfileTap}
            >
              <Text
                fontSize={13}
                fontWeight={scope === 'profile' ? 'semibold' : 'medium'}
                color={scope === 'profile' ? colors.text : colors.textMuted}
                numberOfLines={1}
                iosRenderer="core-text"
              >
                profile.yaml
              </Text>
            </View>
            <View
              layout={{ flex: 1, paddingVertical: 8, alignItems: 'center' }}
              style={{
                background: scope === 'global' ? colors.surface : undefined,
                cornerRadius: 9,
              }}
              gestureRecognizers={selectGlobalTap}
            >
              <Text
                fontSize={13}
                fontWeight={scope === 'global' ? 'semibold' : 'medium'}
                color={scope === 'global' ? colors.text : colors.textMuted}
                numberOfLines={1}
                iosRenderer="core-text"
              >
                config.yaml
              </Text>
            </View>
          </View>

          <View
            layout={{
              flexDirection: 'row',
              alignItems: 'center',
              justifyContent: 'space-between',
            }}
          >
            <Text fontSize={12} color={colors.textMuted} iosRenderer="label">
              Auto-backup & schema validation enabled
            </Text>
            <GlassButton
              label={saving ? 'Saving…' : 'Save YAML'}
              compact
              variant="primary"
              disabled={!loaded || loading || saving}
              onPress={() => void handleSave()}
            />
          </View>

          {flash ? (
            <Text fontSize={13} color={colors.success} iosRenderer="label">
              {flash}
            </Text>
          ) : null}

          {error ? (
            <Text fontSize={13} color={colors.error} iosRenderer="label">
              {error}
            </Text>
          ) : null}

          {loading ? (
            <Text fontSize={14} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              Loading YAML…
            </Text>
          ) : (
            <TextInput
              key={`${scope}-${revision}`}
              multiline
              defaultValue={activeYaml}
              placeholder="YAML configuration…"
              layout={{ height: 380, padding: 12, borderWidth: 1 }}
              style={{
                background: colors.surface,
                borderColor: colors.border,
                cornerRadius: 14,
              }}
              onTextChanged={(c) => {
                if (scope === 'profile') {
                  setProfileYaml(c.text)
                } else {
                  setGlobalYaml(c.text)
                }
              }}
            />
          )}
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
