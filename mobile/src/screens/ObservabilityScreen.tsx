import { useCallback, useEffect, useRef, useState } from 'react'
import { ScrollView, ScrollViewContent, Text, useSafeAreaInsets, View } from 'nitro-ui-renderer'
import { formatNetworkError, zhermexApi } from '../api/client'
import type { HealthDetailsResponse, UsageStatsResponse } from '../api/types'
import { GlassButton } from '../components/GlassButton'
import { useAuth } from '../context/AuthContext'
import { useTheme } from '../theme'

const DAY_WINDOWS = [
  { label: '7d', days: 7 },
  { label: '30d', days: 30 },
  { label: '90d', days: 90 },
  { label: 'All', days: 0 },
] as const

function formatTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`
  if (n >= 10_000) return `${(n / 1_000).toFixed(1)}k`
  return String(n)
}

function formatMs(ms: number | null | undefined): string {
  if (ms == null) return '—'
  if (ms >= 60_000) return `${(ms / 60_000).toFixed(1)}m`
  if (ms >= 1_000) return `${(ms / 1_000).toFixed(2)}s`
  return `${Math.round(ms)}ms`
}

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${bytes} B`
}

function formatUptime(secs: number): string {
  const days = Math.floor(secs / 86_400)
  const hours = Math.floor((secs % 86_400) / 3_600)
  const mins = Math.floor((secs % 3_600) / 60)
  if (days > 0) return `${days}d ${hours}h`
  if (hours > 0) return `${hours}h ${mins}m`
  if (mins > 0) return `${mins}m ${secs % 60}s`
  return `${secs}s`
}

function formatUsd(cost: number | null | undefined): string {
  if (cost == null) return '—'
  if (cost === 0) return '$0.00'
  if (cost < 0.01) return `$${cost.toFixed(4)}`
  return `$${cost.toFixed(2)}`
}

export function ObservabilityScreen() {
  const insets = useSafeAreaInsets()
  const { colors } = useTheme()
  const { profileVersion } = useAuth()

  const [days, setDays] = useState<number>(30)
  const [stats, setStats] = useState<UsageStatsResponse | null>(null)
  const [health, setHealth] = useState<HealthDetailsResponse | null>(null)
  const [loading, setLoading] = useState(true)
  const [refreshing, setRefreshing] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const loadSeqRef = useRef(0)

  const loadData = useCallback(
    async (showRefreshing = false) => {
      const requestId = ++loadSeqRef.current
      if (showRefreshing) setRefreshing(true)
      try {
        const [statsRes, healthRes] = await Promise.all([
          zhermexApi.usageStats(days),
          zhermexApi.healthDetails(),
        ])
        if (requestId !== loadSeqRef.current) return
        setStats(statsRes)
        setHealth(healthRes)
        setError(null)
      } catch (err) {
        if (requestId !== loadSeqRef.current) return
        setError(formatNetworkError(err))
      } finally {
        if (requestId === loadSeqRef.current) {
          setLoading(false)
          setRefreshing(false)
        }
      }
    },
    [days],
  )

  useEffect(() => {
    void loadData(false)
  }, [loadData, profileVersion])

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <ScrollView layout={{ flex: 1 }} contentInsetAdjustmentBehavior="automatic">
        <ScrollViewContent
          layout={{
            paddingHorizontal: 16,
            paddingTop: 14,
            paddingBottom: insets.bottom + 96,
            gap: 14,
          }}
        >
          <View layout={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
            {DAY_WINDOWS.map((opt) => (
              <GlassButton
                key={opt.label}
                label={opt.label}
                compact
                variant={days === opt.days ? 'primary' : 'default'}
                onPress={() => setDays(opt.days)}
              />
            ))}
            <View layout={{ flex: 1 }} />
            <GlassButton
              label={refreshing ? '…' : 'Refresh'}
              compact
              disabled={refreshing}
              onPress={() => void loadData(true)}
            />
          </View>

          {error ? (
            <Text fontSize={13} color={colors.error} iosRenderer="label">
              {error}
            </Text>
          ) : null}

          {loading ? (
            <Text fontSize={14} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              Loading usage & system health…
            </Text>
          ) : null}

          {stats ? (
            <View layout={{ gap: 14 }}>
              {/* Totals */}
              <View
                layout={{ padding: 16, borderWidth: 1, gap: 8 }}
                style={{
                  background: colors.surface,
                  borderColor: colors.border,
                  cornerRadius: 16,
                }}
              >
                <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  USAGE SUMMARY
                </Text>
                <Text fontSize={22} fontWeight="bold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
                  {`${formatTokens(stats.totals.total_tokens)} tokens`}
                </Text>
                <Text fontSize={13} color={colors.textMuted} iosRenderer="label">
                  {`${formatTokens(stats.totals.prompt_tokens)} prompt · ${formatTokens(stats.totals.completion_tokens)} completion`}
                </Text>
                <Text fontSize={13} color={colors.text} iosRenderer="label">
                  {`${stats.totals.runs_total} runs (${stats.totals.runs_completed} ok, ${stats.totals.runs_failed} failed) · ${stats.totals.turns_total} turns`}
                </Text>
                <Text fontSize={13} color={colors.textMuted} iosRenderer="label">
                  {`Avg TTFT: ${formatMs(stats.totals.avg_ttft_ms)} · Avg run: ${formatMs(stats.totals.avg_duration_ms)}`}
                </Text>
                {stats.totals.estimated_cost_usd != null ? (
                  <Text fontSize={13} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
                    {`Estimated cost: ${formatUsd(stats.totals.estimated_cost_usd)}`}
                  </Text>
                ) : null}
              </View>

              {/* Chat vs Cron */}
              <View
                layout={{ padding: 16, borderWidth: 1, gap: 8 }}
                style={{
                  background: colors.surface,
                  borderColor: colors.border,
                  cornerRadius: 16,
                }}
              >
                <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  CHAT VS. CRONS
                </Text>
                <Text fontSize={14} color={colors.text} iosRenderer="label">
                  {`Chat: ${stats.by_source.chat.runs} runs · ${formatTokens(stats.by_source.chat.total_tokens)} tokens`}
                </Text>
                <Text fontSize={14} color={colors.text} iosRenderer="label">
                  {`Crons: ${stats.by_source.cron.runs} runs · ${formatTokens(stats.by_source.cron.total_tokens)} tokens`}
                </Text>
              </View>

              {/* Models */}
              <View
                layout={{ padding: 16, borderWidth: 1, gap: 8 }}
                style={{
                  background: colors.surface,
                  borderColor: colors.border,
                  cornerRadius: 16,
                }}
              >
                <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  MODELS
                </Text>
                {stats.by_model.length === 0 ? (
                  <Text fontSize={13} color={colors.textMuted} iosRenderer="label">
                    No model runs recorded in this window.
                  </Text>
                ) : (
                  stats.by_model.map((m) => (
                    <View key={m.model} layout={{ gap: 2 }}>
                      <Text fontSize={14} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
                        {m.model}
                      </Text>
                      <Text fontSize={12} color={colors.textMuted} iosRenderer="label">
                        {`${m.runs} runs · ${formatTokens(m.total_tokens)} tokens · TTFT ${formatMs(m.avg_ttft_ms)}${m.estimated_cost_usd != null ? ` · ${formatUsd(m.estimated_cost_usd)}` : ''}`}
                      </Text>
                    </View>
                  ))
                )}
              </View>

              {/* Tools */}
              <View
                layout={{ padding: 16, borderWidth: 1, gap: 8 }}
                style={{
                  background: colors.surface,
                  borderColor: colors.border,
                  cornerRadius: 16,
                }}
              >
                <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  TOOLS & MCP CALLS
                </Text>
                {stats.tools.length === 0 ? (
                  <Text fontSize={13} color={colors.textMuted} iosRenderer="label">
                    No tool calls recorded in this window.
                  </Text>
                ) : (
                  stats.tools.slice(0, 12).map((t) => (
                    <View key={`${t.tool_name}-${t.mcp_server ?? ''}`} layout={{ gap: 2 }}>
                      <Text fontSize={14} fontWeight="medium" color={colors.text} numberOfLines={1} iosRenderer="core-text">
                        {t.mcp_server ? `${t.tool_name} (${t.mcp_server})` : t.tool_name}
                      </Text>
                      <Text
                        fontSize={12}
                        color={t.errors > 0 ? colors.error : colors.textMuted}
                        iosRenderer="label"
                      >
                        {`${t.calls} calls · ${t.errors} err · avg ${formatMs(t.avg_duration_ms)}`}
                      </Text>
                    </View>
                  ))
                )}
              </View>
            </View>
          ) : null}

          {health ? (
            <View
              layout={{ padding: 16, borderWidth: 1, gap: 8 }}
              style={{
                background: colors.surface,
                borderColor: colors.border,
                cornerRadius: 16,
              }}
            >
              <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                SYSTEM HEALTH
              </Text>
              <Text fontSize={14} color={colors.text} iosRenderer="label">
                {`Zhermex v${health.version} · Uptime ${formatUptime(health.uptime_secs)}`}
              </Text>
              <Text fontSize={13} color={colors.textMuted} iosRenderer="label">
                {`Active runs: ${health.active_runs.profile_count} profile / ${health.active_runs.total_count} total`}
              </Text>
              <Text fontSize={13} color={colors.textMuted} iosRenderer="label">
                {`Storage: ${formatBytes(health.storage.profile_db_bytes)} state.db · ${formatBytes(health.storage.global_db_bytes)} global.db`}
              </Text>
              <Text fontSize={13} color={colors.textMuted} iosRenderer="label">
                {`Data: ${health.storage.profile_sessions_count} sessions · ${health.storage.profile_messages_count} messages · ${health.storage.profile_runs_count} runs`}
              </Text>
              <Text fontSize={13} color={colors.textMuted} iosRenderer="label">
                {`MCP: ${health.mcp.connected}/${health.mcp.enabled} connected (${health.mcp.failed} failed)`}
              </Text>
              <Text fontSize={13} color={colors.textMuted} iosRenderer="label">
                {`Crons: ${health.crons.enabled}/${health.crons.total} enabled · ${health.crons.running} running`}
              </Text>
              <Text fontSize={13} color={colors.textMuted} iosRenderer="label">
                {`Telemetry: logs=${health.observability.log_format} · OTLP=${health.observability.otlp_enabled ? health.observability.otlp_protocol : 'off'}`}
              </Text>
            </View>
          ) : null}
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
