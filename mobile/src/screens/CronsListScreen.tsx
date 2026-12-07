import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useNavigation, type StackNavigationProp } from 'nitro-ui-navigation'
import {
  createListDataSource,
  List,
  TapGestureRecognizer,
  Text,
  useSafeAreaInsets,
  View,
  type ListRenderers,
} from 'nitro-ui-renderer'
import { formatNetworkError, zhermexApi } from '../api/client'
import type { CronRecord } from '../api/types'
import { GlassButton } from '../components/GlassButton'
import { useAuth } from '../context/AuthContext'
import type { CronsStackParamList } from '../navigation/types'
import { useTheme } from '../theme'

type CronRows = {
  cron: CronRecord
  empty: { message: string }
}

function CronCard({
  cron,
  onOpen,
}: {
  cron: CronRecord
  onOpen: (cron: CronRecord) => void
}) {
  const { colors } = useTheme()
  const cronRef = useRef(cron)
  cronRef.current = cron
  const onOpenRef = useRef(onOpen)
  onOpenRef.current = onOpen

  const tap = useMemo(() => {
    const gesture = new TapGestureRecognizer()
    gesture.onTap = () => onOpenRef.current(cronRef.current)
    return [gesture]
  }, [])

  const statusColor = !cron.enabled
    ? colors.textMuted
    : cron.last_status === 'error'
      ? colors.error
      : colors.success

  const lastStatusText = cron.last_status
    ? `Last: ${cron.last_status}`
    : cron.enabled
      ? 'Scheduled'
      : 'Paused'

  return (
    <View layout={{ paddingHorizontal: 16, paddingVertical: 5 }}>
      <View
        layout={{
          paddingHorizontal: 14,
          paddingVertical: 13,
          borderWidth: 1,
          gap: 6,
        }}
        style={{
          background: colors.surface,
          borderColor: colors.border,
          cornerRadius: 14,
        }}
        gestureRecognizers={tap}
      >
        <View
          layout={{
            flexDirection: 'row',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 8,
          }}
        >
          <View layout={{ flexDirection: 'row', alignItems: 'center', gap: 7, flex: 1 }}>
            <View
              layout={{ width: 8, height: 8 }}
              style={{ background: statusColor, cornerRadius: 4 }}
            />
            <Text
              fontSize={16}
              fontWeight="semibold"
              color={colors.text}
              numberOfLines={1}
              iosRenderer="core-text"
              layout={{ flex: 1 }}
            >
              {cron.name}
            </Text>
          </View>
          <View
            layout={{ paddingHorizontal: 8, paddingVertical: 3 }}
            style={{ background: colors.surfaceMuted, cornerRadius: 8 }}
          >
            <Text fontSize={11} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              {cron.kind}
            </Text>
          </View>
        </View>

        <View
          layout={{
            flexDirection: 'row',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 8,
          }}
        >
          <Text fontSize={13} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text" layout={{ flex: 1 }}>
            {`${cron.schedule} · ${cron.timezone}`}
          </Text>
          <Text
            fontSize={12}
            fontWeight="medium"
            color={cron.last_status === 'error' ? colors.error : colors.textMuted}
            numberOfLines={1}
            iosRenderer="core-text"
          >
            {lastStatusText}
          </Text>
        </View>
      </View>
    </View>
  )
}

function createCronsSource() {
  return createListDataSource<CronRows>({
    isContentEqualByType: {
      cron: (a, b) =>
        a.data.id === b.data.id &&
        a.data.name === b.data.name &&
        a.data.enabled === b.data.enabled &&
        a.data.schedule === b.data.schedule &&
        a.data.timezone === b.data.timezone &&
        a.data.kind === b.data.kind &&
        a.data.last_status === b.data.last_status &&
        a.data.updated_at === b.data.updated_at,
      empty: (a, b) => a.data.message === b.data.message,
    },
  })
}

export function CronsListScreen() {
  const insets = useSafeAreaInsets()
  const { colors } = useTheme()
  const navigation = useNavigation<StackNavigationProp<CronsStackParamList>>()
  const { activeProfile, profileVersion } = useAuth()

  const [dataSource] = useState(createCronsSource)
  const [refreshing, setRefreshing] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const loadCrons = useCallback(
    async (silent = false) => {
      if (!silent) setRefreshing(true)
      setError(null)
      try {
        const items = await zhermexApi.listCrons()
        if (items.length === 0) {
          dataSource.replaceData([
            {
              type: 'empty',
              key: 'empty-crons',
              data: {
                message: 'No scheduled jobs yet. Tap New cron to automate prompts or scripts.',
              },
            },
          ])
        } else {
          dataSource.replaceData(
            items.map((cron) => ({
              type: 'cron' as const,
              key: cron.id,
              data: cron,
            })),
          )
        }
      } catch (err) {
        setError(formatNetworkError(err))
      } finally {
        if (!silent) setRefreshing(false)
      }
    },
    [dataSource],
  )

  useEffect(() => {
    void loadCrons()
  }, [loadCrons, profileVersion])

  useEffect(() => {
    return navigation.addListener('focus', () => {
      void loadCrons(true)
    })
  }, [loadCrons, navigation])

  const openDetail = useCallback(
    (cron: CronRecord) => {
      navigation.push('CronDetail', { cronId: cron.id, name: cron.name })
    },
    [navigation],
  )

  const openCreate = useCallback(() => {
    navigation.push('CronEditor', { cronId: undefined })
  }, [navigation])

  const renderers = useMemo<ListRenderers<CronRows>>(
    () => ({
      cron: ({ item }) => <CronCard cron={item.data} onOpen={openDetail} />,
      empty: ({ item }) => (
        <View layout={{ paddingHorizontal: 28, paddingVertical: 64, alignItems: 'center' }}>
          <Text fontSize={15} lineHeight={21} color={colors.textMuted} textAlign="center" iosRenderer="label">
            {item.data.message}
          </Text>
        </View>
      ),
    }),
    [colors.textMuted, openDetail],
  )

  const refreshControl = useMemo(
    () => ({
      refreshing,
      onRefresh: () => void loadCrons(),
    }),
    [loadCrons, refreshing],
  )

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <View
        layout={{
          paddingTop: insets.top + 12,
          paddingBottom: 12,
          paddingHorizontal: 16,
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'space-between',
        }}
        style={{ background: colors.background }}
      >
        <View layout={{ flex: 1 }}>
          <Text fontSize={28} fontWeight="bold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
            Crons
          </Text>
          {activeProfile ? (
            <Text fontSize={13} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text" layout={{ marginTop: 2 }}>
              {`Profile · ${activeProfile.display_name}`}
            </Text>
          ) : null}
        </View>
        <GlassButton label="New cron" compact variant="primary" onPress={openCreate} />
      </View>

      <View layout={{ height: 1 }} style={{ background: colors.border }} />

      {error ? (
        <View
          layout={{ marginHorizontal: 16, marginTop: 10, padding: 12, borderWidth: 1 }}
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

      <List
        dataSource={dataSource}
        renderers={renderers}
        estimatedItemSize={76}
        contentPadding={{ top: 8, bottom: insets.bottom + 96 }}
        refreshControl={refreshControl}
        layout={{ flex: 1 }}
      />
    </View>
  )
}
