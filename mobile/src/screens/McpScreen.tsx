import { useCallback, useEffect, useState } from 'react'
import { ScrollView, ScrollViewContent, Text, useSafeAreaInsets, View } from 'nitro-ui-renderer'
import { formatNetworkError, zhermexApi } from '../api/client'
import type { McpServerStatus } from '../api/types'
import { CollapsibleBlock } from '../components/CollapsibleBlock'
import { GlassButton } from '../components/GlassButton'
import { useAuth } from '../context/AuthContext'
import { useTheme } from '../theme'

export function McpScreen() {
  const insets = useSafeAreaInsets()
  const { colors } = useTheme()
  const { profileVersion } = useAuth()

  const [servers, setServers] = useState<McpServerStatus[]>([])
  const [loading, setLoading] = useState(true)
  const [reloading, setReloading] = useState(false)
  const [flash, setFlash] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  const loadServers = useCallback(async () => {
    try {
      const list = await zhermexApi.listMcpServers()
      setServers(list)
      setError(null)
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => {
    void loadServers()
  }, [loadServers, profileVersion])

  const handleReload = useCallback(async () => {
    setReloading(true)
    setFlash(null)
    setError(null)
    try {
      const list = await zhermexApi.reloadMcpServers()
      setServers(list)
      setFlash(`Reloaded ${list.length} MCP server(s).`)
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setReloading(false)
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
            gap: 14,
          }}
        >
          <GlassButton
            label={reloading ? 'Reloading MCP servers…' : 'Reload MCP servers'}
            variant="primary"
            fullWidth
            disabled={reloading}
            onPress={() => void handleReload()}
          />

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
              Loading MCP servers…
            </Text>
          ) : servers.length === 0 ? (
            <View
              layout={{ padding: 18, borderWidth: 1 }}
              style={{
                background: colors.surface,
                borderColor: colors.border,
                cornerRadius: 14,
              }}
            >
              <Text fontSize={14} color={colors.textMuted} iosRenderer="label">
                No MCP servers configured in this profile. Add them under Config (YAML).
              </Text>
            </View>
          ) : (
            servers.map((srv) => {
              const dotColor = !srv.enabled
                ? colors.textMuted
                : srv.connected
                  ? colors.success
                  : colors.error
              const toolsText =
                srv.tools.length > 0
                  ? srv.tools.map((t) => `• ${t.name}${t.description ? ` — ${t.description}` : ''}`).join('\n')
                  : 'No tools discovered.'
              return (
                <View
                  key={srv.name}
                  layout={{ padding: 14, borderWidth: 1, gap: 8 }}
                  style={{
                    background: colors.surface,
                    borderColor: colors.border,
                    cornerRadius: 14,
                  }}
                >
                  <View
                    layout={{
                      flexDirection: 'row',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                    }}
                  >
                    <View layout={{ flexDirection: 'row', alignItems: 'center', gap: 7 }}>
                      <View
                        layout={{ width: 8, height: 8 }}
                        style={{ background: dotColor, cornerRadius: 4 }}
                      />
                      <Text fontSize={16} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
                        {srv.name}
                      </Text>
                    </View>
                    <Text fontSize={12} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                      {srv.transport}
                    </Text>
                  </View>

                  {srv.error ? (
                    <Text fontSize={13} color={colors.error} iosRenderer="label">
                      {srv.error}
                    </Text>
                  ) : null}

                  <CollapsibleBlock
                    title={`Tools (${srv.tools.length})`}
                    subtitle={srv.connected ? 'connected' : 'offline'}
                    statusColor={dotColor}
                    content={toolsText}
                    defaultOpen={false}
                  />
                </View>
              )
            })
          )}
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
