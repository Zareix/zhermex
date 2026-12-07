import { useCallback, useEffect, useRef, useState } from 'react'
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
import type { TextInput as NativeTextInput } from 'nitro-ui-renderer/hybrids'
import { formatNetworkError, zhermexApi } from '../api/client'
import type { AuthTokenRecord } from '../api/types'
import { GlassButton } from '../components/GlassButton'
import { useTheme } from '../theme'

export function TokensScreen() {
  const insets = useSafeAreaInsets()
  const keyboardInset = useKeyboardInset()
  const { colors } = useTheme()

  const [tokens, setTokens] = useState<AuthTokenRecord[]>([])
  const [loading, setLoading] = useState(true)
  const [label, setLabel] = useState('')
  const [creating, setCreating] = useState(false)
  const [createdToken, setCreatedToken] = useState<string | null>(null)
  const [revokingId, setRevokingId] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const labelRef = useRef<NativeTextInput | null>(null)

  const loadTokens = useCallback(async () => {
    try {
      const list = await zhermexApi.listTokens()
      setTokens(list)
      setError(null)
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => {
    void loadTokens()
  }, [loadTokens])

  const handleCreate = useCallback(async () => {
    const trimmed = label.trim()
    if (trimmed.length === 0) {
      setError('Enter a label for the new token.')
      return
    }
    await Keyboard.dismiss()
    setCreating(true)
    setError(null)
    try {
      const res = await zhermexApi.createToken({ label: trimmed, ttl_days: 365 })
      setCreatedToken(res.token)
      setLabel('')
      labelRef.current?.setText('')
      await loadTokens()
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setCreating(false)
    }
  }, [label, loadTokens])

  const handleRevoke = useCallback(
    async (id: string) => {
      setRevokingId(id)
      setError(null)
      try {
        await zhermexApi.revokeToken(id)
        await loadTokens()
      } catch (err) {
        setError(formatNetworkError(err))
      } finally {
        setRevokingId(null)
      }
    },
    [loadTokens],
  )

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <ScrollView layout={{ flex: 1 }} contentInsetAdjustmentBehavior="automatic">
        <ScrollViewContent
          layout={{
            paddingHorizontal: 16,
            paddingTop: 14,
            paddingBottom: insets.bottom + keyboardInset + 96,
            gap: 16,
          }}
        >
          <View
            layout={{ padding: 16, borderWidth: 1, gap: 10 }}
            style={{
              background: colors.surface,
              borderColor: colors.border,
              cornerRadius: 16,
            }}
          >
            <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              NEW API TOKEN (365 DAYS)
            </Text>
            <TextInput
              ref={labelRef}
              placeholder="Label (e.g. iPad, CLI)"
              layout={{ paddingHorizontal: 12, height: 42, borderWidth: 1 }}
              style={{
                background: colors.surfaceMuted,
                borderColor: colors.border,
                cornerRadius: 10,
              }}
              onTextChanged={(c) => setLabel(c.text)}
            />
            <GlassButton
              label={creating ? 'Generating…' : 'Generate token'}
              variant="primary"
              fullWidth
              disabled={creating}
              onPress={() => void handleCreate()}
            />
          </View>

          {createdToken ? (
            <View
              layout={{ padding: 14, borderWidth: 1, gap: 6 }}
              style={{
                background: colors.surface,
                borderColor: colors.success,
                cornerRadius: 14,
              }}
            >
              <Text fontSize={12} fontWeight="semibold" color={colors.success} numberOfLines={1} iosRenderer="core-text">
                TOKEN CREATED (SHOWN ONCE)
              </Text>
              <Text fontSize={13} color={colors.text} iosRenderer="label">
                {createdToken}
              </Text>
            </View>
          ) : null}

          {error ? (
            <Text fontSize={13} color={colors.error} iosRenderer="label">
              {error}
            </Text>
          ) : null}

          <View layout={{ gap: 8 }}>
            <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              {`ACTIVE TOKENS (${tokens.length})`}
            </Text>

            {loading ? (
              <Text fontSize={14} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                Loading tokens…
              </Text>
            ) : (
              tokens.map((token) => (
                <View
                  key={token.id}
                  layout={{
                    padding: 14,
                    borderWidth: 1,
                    flexDirection: 'row',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 10,
                  }}
                  style={{
                    background: colors.surface,
                    borderColor: colors.border,
                    cornerRadius: 14,
                  }}
                >
                  <View layout={{ flex: 1 }}>
                    <Text fontSize={15} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
                      {token.label || 'Session token'}
                    </Text>
                    <Text fontSize={12} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text" layout={{ marginTop: 2 }}>
                      {token.expires_at
                        ? `Expires ${new Date(token.expires_at).toLocaleDateString()}`
                        : 'No expiration'}
                    </Text>
                  </View>
                  <GlassButton
                    label={revokingId === token.id ? '…' : 'Revoke'}
                    compact
                    variant="destructive"
                    disabled={revokingId === token.id}
                    onPress={() => void handleRevoke(token.id)}
                  />
                </View>
              ))
            )}
          </View>
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
