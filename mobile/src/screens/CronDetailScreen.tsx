import { useCallback, useEffect, useRef, useState } from 'react'
import { SelectableText } from 'app-selectabletext'
import { useNavigation, type StackNavigationProp } from 'nitro-ui-navigation'
import {
  ScrollView,
  ScrollViewContent,
  Text,
  useSafeAreaInsets,
  View,
} from 'nitro-ui-renderer'
import { formatNetworkError, zhermexApi } from '../api/client'
import type { CronDetailResponse } from '../api/types'
import { GlassButton } from '../components/GlassButton'
import type { CronsStackParamList } from '../navigation/types'
import { useTheme } from '../theme'

interface CronDetailScreenProps {
  route: {
    params: CronsStackParamList['CronDetail']
  }
}

function formatRunDate(iso: string | null): string {
  if (!iso) return '—'
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return iso
  return date.toLocaleString()
}

export function CronDetailScreen({ route }: CronDetailScreenProps) {
  const { cronId } = route.params
  const insets = useSafeAreaInsets()
  const { colors } = useTheme()
  const navigation = useNavigation<StackNavigationProp<CronsStackParamList>>()

  const [detail, setDetail] = useState<CronDetailResponse | null>(null)
  const [loading, setLoading] = useState(true)
  const [busy, setBusy] = useState(false)
  const [confirmDelete, setConfirmDelete] = useState(false)
  const [flash, setFlash] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const reloadTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)

  useEffect(() => {
    return () => {
      if (reloadTimerRef.current) {
        clearTimeout(reloadTimerRef.current)
        reloadTimerRef.current = null
      }
    }
  }, [])

  const loadDetail = useCallback(async () => {
    try {
      const res = await zhermexApi.getCron(cronId)
      setDetail(res)
      navigation.setOptions({ title: res.cron.name })
      setError(null)
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setLoading(false)
    }
  }, [cronId, navigation])

  useEffect(() => {
    void loadDetail()
  }, [loadDetail])

  useEffect(() => {
    return navigation.addListener('focus', () => {
      void loadDetail()
    })
  }, [loadDetail, navigation])

  const handleRunNow = useCallback(async () => {
    setBusy(true)
    setFlash(null)
    setError(null)
    try {
      await zhermexApi.runCronNow(cronId)
      setFlash('Run triggered.')
      reloadTimerRef.current = setTimeout(() => {
        reloadTimerRef.current = null
        void loadDetail()
      }, 900)
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setBusy(false)
    }
  }, [cronId, loadDetail])

  const handleToggleEnabled = useCallback(async () => {
    if (!detail) return
    setBusy(true)
    setFlash(null)
    setError(null)
    try {
      const nextEnabled = !detail.cron.enabled
      await zhermexApi.updateCron(cronId, { enabled: nextEnabled })
      setFlash(nextEnabled ? 'Cron resumed.' : 'Cron paused.')
      await loadDetail()
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setBusy(false)
    }
  }, [cronId, detail, loadDetail])

  const handleDelete = useCallback(async () => {
    if (!confirmDelete) {
      setConfirmDelete(true)
      return
    }
    setBusy(true)
    setError(null)
    try {
      await zhermexApi.deleteCron(cronId)
      navigation.goBack()
    } catch (err) {
      setError(formatNetworkError(err))
      setBusy(false)
    }
  }, [confirmDelete, cronId, navigation])

  const cron = detail?.cron

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <ScrollView layout={{ flex: 1 }} contentInsetAdjustmentBehavior="automatic">
        <ScrollViewContent
          layout={{
            paddingHorizontal: 16,
            paddingTop: 14,
            paddingBottom: insets.bottom + 100,
            gap: 14,
          }}
        >
          {loading ? (
            <Text fontSize={14} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              Loading job details…
            </Text>
          ) : null}

          {error ? (
            <View
              layout={{ padding: 12, borderWidth: 1 }}
              style={{
                background: colors.surface,
                borderColor: colors.error,
                cornerRadius: 12,
              }}
            >
              <Text fontSize={13} color={colors.error} iosRenderer="label">
                {error}
              </Text>
            </View>
          ) : null}

          {flash ? (
            <View
              layout={{ padding: 12, borderWidth: 1 }}
              style={{
                background: colors.surface,
                borderColor: colors.success,
                cornerRadius: 12,
              }}
            >
              <Text fontSize={13} color={colors.success} iosRenderer="label">
                {flash}
              </Text>
            </View>
          ) : null}

          {cron ? (
            <View layout={{ gap: 14 }}>
              <View
                layout={{ padding: 16, borderWidth: 1, gap: 10 }}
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
                  <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                    {`${cron.kind.toUpperCase()} · ${cron.enabled ? 'ACTIVE' : 'PAUSED'}`}
                  </Text>
                  <Text fontSize={12} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                    {`Notify: ${cron.notify_policy}${cron.notify_group ? ` · ${cron.notify_group}` : ''}`}
                  </Text>
                </View>

                <Text fontSize={17} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
                  {`${cron.schedule} (${cron.timezone})`}
                </Text>

                <Text fontSize={13} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  {`Next run: ${formatRunDate(cron.next_run_at)}`}
                </Text>

                <View layout={{ height: 1 }} style={{ background: colors.border }} />

                <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  {cron.payload.kind === 'prompt' ? 'PROMPT' : 'COMMAND'}
                </Text>
                <SelectableText
                  fontSize={14}
                  lineHeight={20}
                  color={colors.text}
                  monospace={cron.payload.kind !== 'prompt'}
                >
                  {cron.payload.kind === 'prompt' ? cron.payload.prompt : cron.payload.command}
                </SelectableText>

                {cron.payload.kind === 'prompt' && cron.payload.preflight ? (
                  <View layout={{ marginTop: 4 }}>
                    <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                      PREFLIGHT
                    </Text>
                    <Text fontSize={13} color={colors.textMuted} iosRenderer="label" layout={{ marginTop: 2 }}>
                      {cron.payload.preflight}
                    </Text>
                  </View>
                ) : null}
              </View>

              <View layout={{ flexDirection: 'row', gap: 10 }}>
                <View layout={{ flex: 1 }}>
                  <GlassButton
                    label={detail.is_running ? 'Running…' : 'Run now'}
                    variant="primary"
                    fullWidth
                    disabled={busy || detail.is_running}
                    onPress={() => void handleRunNow()}
                  />
                </View>
                <View layout={{ flex: 1 }}>
                  <GlassButton
                    label={cron.enabled ? 'Pause' : 'Resume'}
                    fullWidth
                    disabled={busy}
                    onPress={() => void handleToggleEnabled()}
                  />
                </View>
              </View>

              <View layout={{ flexDirection: 'row', gap: 10 }}>
                <View layout={{ flex: 1 }}>
                  <GlassButton
                    label="Edit"
                    fullWidth
                    disabled={busy}
                    onPress={() => navigation.push('CronEditor', { cronId: cron.id })}
                  />
                </View>
                <View layout={{ flex: 1 }}>
                  <GlassButton
                    label={confirmDelete ? 'Confirm delete' : 'Delete'}
                    variant="destructive"
                    fullWidth
                    disabled={busy}
                    onPress={() => void handleDelete()}
                  />
                </View>
              </View>

              <View layout={{ marginTop: 6, gap: 8 }}>
                <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  {`RECENT RUNS (${detail.runs.length})`}
                </Text>

                {detail.runs.length === 0 ? (
                  <View
                    layout={{ padding: 16, borderWidth: 1 }}
                    style={{
                      background: colors.surface,
                      borderColor: colors.border,
                      cornerRadius: 14,
                    }}
                  >
                    <Text fontSize={14} color={colors.textMuted} iosRenderer="label">
                      No runs recorded yet.
                    </Text>
                  </View>
                ) : (
                  detail.runs.map((run) => {
                    const dotColor =
                      run.status === 'ok'
                        ? colors.success
                        : run.status === 'error'
                          ? colors.error
                          : colors.warning
                    return (
                      <View
                        key={run.id}
                        layout={{ padding: 14, borderWidth: 1, gap: 6 }}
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
                          <View layout={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
                            <View
                              layout={{ width: 8, height: 8 }}
                              style={{ background: dotColor, cornerRadius: 4 }}
                            />
                            <Text fontSize={14} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
                              {run.status}
                            </Text>
                            {run.exit_code !== null ? (
                              <Text fontSize={12} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                                {`(exit ${run.exit_code})`}
                              </Text>
                            ) : null}
                          </View>
                          <Text fontSize={12} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                            {formatRunDate(run.started_at)}
                          </Text>
                        </View>
                        {run.output_excerpt ? (
                          <SelectableText
                            fontSize={13}
                            lineHeight={18}
                            color={colors.textMuted}
                            monospace
                          >
                            {run.output_excerpt}
                          </SelectableText>
                        ) : null}
                      </View>
                    )
                  })
                )}
              </View>
            </View>
          ) : null}
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
