import { useCallback, useEffect, useMemo, useState } from 'react'
import { useNavigation, type StackNavigationProp } from 'nitro-ui-navigation'
import {
  ScrollView,
  ScrollViewContent,
  TapGestureRecognizer,
  Text,
  useSafeAreaInsets,
  View,
} from 'nitro-ui-renderer'
import { checkHealth, formatNetworkError } from '../api/client'
import type { HealthResponse } from '../api/types'
import { GlassButton } from '../components/GlassButton'
import { useAuth } from '../context/AuthContext'
import type { SettingsStackParamList } from '../navigation/types'
import { useTheme } from '../theme'

type ConnectionState =
  | { kind: 'idle' }
  | { kind: 'checking' }
  | { kind: 'connected'; health: HealthResponse }
  | { kind: 'error'; message: string }

function NavRow({
  title,
  subtitle,
  value,
  isLast = false,
  onPress,
}: {
  title: string
  subtitle?: string
  value?: string
  isLast?: boolean
  onPress: () => void
}) {
  const { colors } = useTheme()
  const tap = useMemo(() => {
    const g = new TapGestureRecognizer()
    g.onTap = onPress
    return [g]
  }, [onPress])

  return (
    <View>
      <View
        layout={{
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'space-between',
          paddingVertical: 13,
          gap: 10,
        }}
        gestureRecognizers={tap}
      >
        <View layout={{ flex: 1 }}>
          <Text fontSize={16} fontWeight="medium" color={colors.text} numberOfLines={1} iosRenderer="core-text">
            {title}
          </Text>
          {subtitle ? (
            <Text fontSize={12} color={colors.textMuted} iosRenderer="label" layout={{ marginTop: 2 }}>
              {subtitle}
            </Text>
          ) : null}
        </View>
        <View layout={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
          {value ? (
            <Text fontSize={14} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              {value}
            </Text>
          ) : null}
          <Text fontSize={16} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
            ›
          </Text>
        </View>
      </View>
      {isLast ? null : <View layout={{ height: 1 }} style={{ background: colors.border }} />}
    </View>
  )
}

export function SettingsScreen() {
  const insets = useSafeAreaInsets()
  const { colors } = useTheme()
  const navigation = useNavigation<StackNavigationProp<SettingsStackParamList>>()
  const { serverUrl, user, profiles, activeProfile, logout } = useAuth()
  const [healthState, setHealthState] = useState<ConnectionState>({ kind: 'idle' })

  const runHealthCheck = useCallback(async () => {
    setHealthState({ kind: 'checking' })
    try {
      const health = await checkHealth(serverUrl)
      setHealthState({ kind: 'connected', health })
    } catch (err) {
      setHealthState({ kind: 'error', message: formatNetworkError(err) })
    }
  }, [serverUrl])

  useEffect(() => {
    void runHealthCheck()
  }, [runHealthCheck])

  const statusColor =
    healthState.kind === 'connected'
      ? colors.success
      : healthState.kind === 'error'
        ? colors.error
        : colors.textMuted

  const statusLabel =
    healthState.kind === 'checking'
      ? 'Checking /api/v1/health…'
      : healthState.kind === 'connected'
        ? `Connected · Zhermex v${healthState.health.version}`
        : healthState.kind === 'error'
          ? `Unreachable (${healthState.message})`
          : 'Not checked'

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <ScrollView layout={{ flex: 1 }} contentInsetAdjustmentBehavior="never">
        <ScrollViewContent
          layout={{
            paddingTop: insets.top + 16,
            paddingHorizontal: 16,
            paddingBottom: insets.bottom + 104,
            gap: 18,
          }}
        >
          <Text fontSize={30} fontWeight="bold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
            Settings
          </Text>

          <View
            layout={{ padding: 16, borderWidth: 1, gap: 6 }}
            style={{
              background: colors.surface,
              borderColor: colors.border,
              cornerRadius: 16,
            }}
          >
            <View
              layout={{
                flexDirection: 'row',
                alignItems: 'center',
                justifyContent: 'space-between',
              }}
            >
              <Text fontSize={18} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
                {user ? `@${user.username}` : 'Signed in'}
              </Text>
              <GlassButton
                label={healthState.kind === 'checking' ? '…' : 'Ping'}
                compact
                disabled={healthState.kind === 'checking'}
                onPress={() => void runHealthCheck()}
              />
            </View>
            <Text fontSize={13} color={colors.textMuted} iosRenderer="label">
              {serverUrl}
            </Text>
            <Text fontSize={13} color={statusColor} iosRenderer="label" layout={{ marginTop: 2 }}>
              {statusLabel}
            </Text>
          </View>

          <View layout={{ gap: 6 }}>
            <Text
              fontSize={12}
              fontWeight="semibold"
              color={colors.textMuted}
              numberOfLines={1}
              iosRenderer="core-text"
              layout={{ paddingHorizontal: 4 }}
            >
              AGENT & WORKSPACE
            </Text>
            <View
              layout={{ paddingHorizontal: 16, borderWidth: 1 }}
              style={{
                background: colors.surface,
                borderColor: colors.border,
                cornerRadius: 16,
              }}
            >
              <NavRow
                title="Memory & Soul"
                subtitle="MEMORY.md, USER.md, SOUL.md"
                onPress={() => navigation.push('Memory')}
              />
              <NavRow
                title="Skills"
                subtitle="View, edit and create agent skills"
                onPress={() => navigation.push('SkillsList')}
              />
              <NavRow
                title="MCP Servers"
                subtitle="Connected tools & hot-reload"
                onPress={() => navigation.push('Mcp')}
              />
              <NavRow
                title="Usage & System Health"
                subtitle="Tokens, tool latency, storage & OTLP"
                onPress={() => navigation.push('Observability')}
              />
              <NavRow
                title="Notifications & Web"
                subtitle="Bark test & web tools overview"
                onPress={() => navigation.push('Notifications')}
              />
              <NavRow
                title="Config (YAML)"
                subtitle="Profile & Global configuration"
                isLast
                onPress={() => navigation.push('ConfigYaml')}
              />
            </View>
          </View>

          <View layout={{ gap: 6 }}>
            <Text
              fontSize={12}
              fontWeight="semibold"
              color={colors.textMuted}
              numberOfLines={1}
              iosRenderer="core-text"
              layout={{ paddingHorizontal: 4 }}
            >
              ACCOUNT & ACCESS
            </Text>
            <View
              layout={{ paddingHorizontal: 16, borderWidth: 1 }}
              style={{
                background: colors.surface,
                borderColor: colors.border,
                cornerRadius: 16,
              }}
            >
              <NavRow
                title="Profiles"
                subtitle="Isolated workspaces & histories"
                value={activeProfile ? activeProfile.display_name : `${profiles.length}`}
                onPress={() => navigation.push('Profiles')}
              />
              <NavRow
                title="API Tokens"
                subtitle="Manage Bearer tokens for mobile & CLI"
                isLast
                onPress={() => navigation.push('Tokens')}
              />
            </View>
          </View>

          <GlassButton
            label="Sign out"
            variant="destructive"
            fullWidth
            onPress={() => void logout()}
          />
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
