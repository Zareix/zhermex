import { useCallback, useMemo, useState } from 'react'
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
import {
  checkHealth,
  formatNetworkError,
  isInsecureServerUrl,
  normalizeServerUrl,
} from '../api/client'
import { GlassButton } from '../components/GlassButton'
import { useAuth } from '../context/AuthContext'
import { settingsStorage } from '../storage'
import { useTheme } from '../theme'

type LoginMode = 'password' | 'token'

export function LoginScreen() {
  const insets = useSafeAreaInsets()
  const keyboardInset = useKeyboardInset()
  const { colors } = useTheme()
  const { loginWithPassword, loginWithToken, bootError } = useAuth()

  const [mode, setMode] = useState<LoginMode>('password')
  const [serverUrl, setServerUrl] = useState(() => settingsStorage.getServerUrl())
  // Local dev defaults: debug builds seed this account on the server.
  const [username, setUsername] = useState('admin')
  const [password, setPassword] = useState('password')
  const [apiToken, setApiToken] = useState('')
  const [healthText, setHealthText] = useState<string | null>(null)
  const [healthOk, setHealthOk] = useState<boolean | null>(null)
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<string | null>(bootError)
  const insecureTransport = isInsecureServerUrl(serverUrl)

  const handleCheckServer = useCallback(async () => {
    setHealthText('Checking server…')
    setHealthOk(null)
    try {
      const normalized = normalizeServerUrl(serverUrl)
      settingsStorage.setServerUrl(normalized)
      const health = await checkHealth(normalized)
      setHealthOk(true)
      setHealthText(`Reachable · Zhermex v${health.version}`)
    } catch (err) {
      setHealthOk(false)
      setHealthText(`Unreachable (${formatNetworkError(err)})`)
    }
  }, [serverUrl])

  const handleSubmit = useCallback(async () => {
    await Keyboard.dismiss()
    setError(null)
    setSubmitting(true)
    try {
      if (mode === 'password') {
        if (username.trim().length === 0 || password.length === 0) {
          throw new Error('Username and password are required.')
        }
        await loginWithPassword(serverUrl, username, password)
      } else {
        await loginWithToken(serverUrl, apiToken)
      }
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setSubmitting(false)
    }
  }, [apiToken, loginWithPassword, loginWithToken, mode, password, serverUrl, username])

  const selectPasswordTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => {
      setMode('password')
      setError(null)
    }
    return [tap]
  }, [])

  const selectTokenTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => {
      setMode('token')
      setError(null)
    }
    return [tap]
  }, [])

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <ScrollView layout={{ flex: 1 }} contentInsetAdjustmentBehavior="never">
        <ScrollViewContent
          layout={{
            paddingTop: insets.top + 32,
            paddingHorizontal: 20,
            paddingBottom: insets.bottom + keyboardInset + 32,
          }}
        >
          <Text fontSize={34} fontWeight="bold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
            Zhermex
          </Text>
          <Text fontSize={15} color={colors.textMuted} iosRenderer="label" layout={{ marginTop: 6 }}>
            Sign in to your Zhermex server. Your Bearer token is stored in the iOS Keychain.
          </Text>

          <View
            layout={{ marginTop: 24, padding: 16, borderWidth: 1 }}
            style={{
              background: colors.surface,
              cornerRadius: 16,
              borderColor: colors.border,
            }}
          >
            <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              SERVER URL
            </Text>
            <TextInput
              defaultValue={serverUrl}
              placeholder="http://localhost:8787"
              layout={{ marginTop: 8, paddingHorizontal: 12, height: 44, borderWidth: 1 }}
              style={{
                background: colors.surfaceMuted,
                cornerRadius: 10,
                borderColor: colors.border,
              }}
              onTextChanged={(c) => setServerUrl(c.text)}
            />
            {insecureTransport ? (
              <Text fontSize={12} color={colors.warning} iosRenderer="label" layout={{ marginTop: 6 }}>
                Plain HTTP sends your password and token unencrypted. Use an https:// URL.
              </Text>
            ) : null}

            <View layout={{ flexDirection: 'row', alignItems: 'center', marginTop: 10, gap: 10 }}>
              <GlassButton label="Check" compact onPress={() => void handleCheckServer()} />
              {healthText ? (
                <Text
                  fontSize={13}
                  color={
                    healthOk === true
                      ? colors.success
                      : healthOk === false
                        ? colors.error
                        : colors.textMuted
                  }
                  layout={{ flex: 1 }}
                  numberOfLines={2}
                  iosRenderer="label"
                >
                  {healthText}
                </Text>
              ) : null}
            </View>
          </View>

          <View
            layout={{
              flexDirection: 'row',
              marginTop: 20,
              padding: 4,
              borderWidth: 1,
            }}
            style={{
              background: colors.surfaceMuted,
              cornerRadius: 12,
              borderColor: colors.border,
            }}
          >
            <View
              layout={{ flex: 1, paddingVertical: 8, alignItems: 'center' }}
              style={{
                background: mode === 'password' ? colors.surface : undefined,
                cornerRadius: 9,
              }}
              gestureRecognizers={selectPasswordTap}
            >
              <Text
                fontSize={14}
                fontWeight={mode === 'password' ? 'semibold' : 'medium'}
                color={mode === 'password' ? colors.text : colors.textMuted}
                numberOfLines={1}
                iosRenderer="core-text"
              >
                Password
              </Text>
            </View>
            <View
              layout={{ flex: 1, paddingVertical: 8, alignItems: 'center' }}
              style={{
                background: mode === 'token' ? colors.surface : undefined,
                cornerRadius: 9,
              }}
              gestureRecognizers={selectTokenTap}
            >
              <Text
                fontSize={14}
                fontWeight={mode === 'token' ? 'semibold' : 'medium'}
                color={mode === 'token' ? colors.text : colors.textMuted}
                numberOfLines={1}
                iosRenderer="core-text"
              >
                API Token
              </Text>
            </View>
          </View>

          <View
            layout={{ marginTop: 16, padding: 16, borderWidth: 1 }}
            style={{
              background: colors.surface,
              cornerRadius: 16,
              borderColor: colors.border,
            }}
          >
            {mode === 'password' ? (
              <View>
                <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  USERNAME
                </Text>
                <TextInput
                  key="login-username"
                  defaultValue={username}
                  placeholder="admin"
                  layout={{ marginTop: 8, paddingHorizontal: 12, height: 44, borderWidth: 1 }}
                  style={{
                    background: colors.surfaceMuted,
                    cornerRadius: 10,
                    borderColor: colors.border,
                  }}
                  onTextChanged={(c) => setUsername(c.text)}
                />

                <Text
                  fontSize={12}
                  fontWeight="semibold"
                  color={colors.textMuted}
                  numberOfLines={1}
                  iosRenderer="core-text"
                  layout={{ marginTop: 14 }}
                >
                  PASSWORD
                </Text>
                <TextInput
                  key="login-password"
                  defaultValue={password}
                  placeholder="••••••••"
                  layout={{ marginTop: 8, paddingHorizontal: 12, height: 44, borderWidth: 1 }}
                  style={{
                    background: colors.surfaceMuted,
                    cornerRadius: 10,
                    borderColor: colors.border,
                  }}
                  onTextChanged={(c) => setPassword(c.text)}
                />
              </View>
            ) : (
              <View>
                <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  PERSONAL BEARER TOKEN
                </Text>
                <TextInput
                  key="login-token"
                  defaultValue={apiToken}
                  placeholder="zmx_..."
                  layout={{ marginTop: 8, paddingHorizontal: 12, height: 44, borderWidth: 1 }}
                  style={{
                    background: colors.surfaceMuted,
                    cornerRadius: 10,
                    borderColor: colors.border,
                  }}
                  onTextChanged={(c) => setApiToken(c.text)}
                />
                <Text fontSize={12} color={colors.textMuted} iosRenderer="label" layout={{ marginTop: 8 }}>
                  Generate a long-lived token in Zhermex Web under Settings → API Tokens.
                </Text>
              </View>
            )}

            {error ? (
              <Text fontSize={13} color={colors.error} iosRenderer="label" layout={{ marginTop: 12 }}>
                {error}
              </Text>
            ) : null}

            <View layout={{ marginTop: 18 }}>
              <GlassButton
                label={submitting ? 'Signing in…' : 'Sign in'}
                variant="primary"
                fullWidth
                disabled={submitting}
                onPress={() => void handleSubmit()}
              />
            </View>
          </View>
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
