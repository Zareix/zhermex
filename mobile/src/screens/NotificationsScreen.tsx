import { useCallback, useEffect, useState } from 'react'
import { ScrollView, ScrollViewContent, Text, useSafeAreaInsets, View } from 'nitro-ui-renderer'
import { formatNetworkError, zhermexApi } from '../api/client'
import type { ConfigFullResponse } from '../api/types'
import { GlassButton } from '../components/GlassButton'
import { useAuth } from '../context/AuthContext'
import { useTheme } from '../theme'

export function NotificationsScreen() {
  const insets = useSafeAreaInsets()
  const { colors } = useTheme()
  const { profileVersion } = useAuth()

  const [config, setConfig] = useState<ConfigFullResponse | null>(null)
  const [loading, setLoading] = useState(true)
  const [testing, setTesting] = useState(false)
  const [flash, setFlash] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  const loadConfig = useCallback(async () => {
    try {
      const res = await zhermexApi.getConfig()
      setConfig(res)
      setError(null)
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => {
    void loadConfig()
  }, [loadConfig, profileVersion])

  const handleTestNotify = useCallback(async () => {
    setTesting(true)
    setFlash(null)
    setError(null)
    try {
      const res = await zhermexApi.testNotify({
        title: 'Zhermex iOS',
        body: 'Test notification triggered from NitroUI mobile.',
      })
      setFlash(`Notification sent via "${res.notifier}".`)
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setTesting(false)
    }
  }, [])

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <ScrollView layout={{ flex: 1 }} contentInsetAdjustmentBehavior="automatic">
        <ScrollViewContent
          layout={{
            paddingHorizontal: 16,
            paddingTop: 14,
            paddingBottom: insets.bottom + 96,
            gap: 16,
          }}
        >
          {loading ? (
            <Text fontSize={14} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              Loading configuration…
            </Text>
          ) : config ? (
            <View layout={{ gap: 16 }}>
              <View
                layout={{ padding: 16, borderWidth: 1, gap: 8 }}
                style={{
                  background: colors.surface,
                  borderColor: colors.border,
                  cornerRadius: 16,
                }}
              >
                <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  NOTIFICATIONS (BARK / WEBHOOK)
                </Text>
                <Text fontSize={15} color={colors.text} iosRenderer="label">
                  {`Default notifier: ${config.profile.notifications.default_notifier ?? 'none'}`}
                </Text>
                <Text fontSize={14} color={colors.textMuted} iosRenderer="label">
                  {`Configured notifiers: ${config.notifiers.length > 0 ? config.notifiers.join(', ') : 'none'}`}
                </Text>
                <Text fontSize={14} color={colors.textMuted} iosRenderer="label">
                  {`Long run alert: ${config.profile.notifications.on_long_run_secs ?? 0}s · Cron failure: ${config.profile.notifications.on_cron_failure ? 'on' : 'off'}`}
                </Text>

                <View layout={{ marginTop: 8 }}>
                  <GlassButton
                    label={testing ? 'Sending…' : 'Send test notification'}
                    variant="primary"
                    fullWidth
                    disabled={testing || config.notifiers.length === 0}
                    onPress={() => void handleTestNotify()}
                  />
                </View>
              </View>

              <View
                layout={{ padding: 16, borderWidth: 1, gap: 8 }}
                style={{
                  background: colors.surface,
                  borderColor: colors.border,
                  cornerRadius: 16,
                }}
              >
                <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  WEB TOOLS
                </Text>
                <Text fontSize={15} color={colors.text} numberOfLines={1} iosRenderer="core-text">
                  {`web_fetch: ${config.profile.tools.web_fetch.provider}`}
                </Text>
                <Text fontSize={15} color={colors.text} numberOfLines={1} iosRenderer="core-text">
                  {`web_search: ${config.profile.tools.web_search.provider}`}
                </Text>
                <Text fontSize={12} color={colors.textMuted} iosRenderer="label" layout={{ marginTop: 2 }}>
                  Edit providers, notifiers, or web backends in Config (YAML).
                </Text>
              </View>
            </View>
          ) : null}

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
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
