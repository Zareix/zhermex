import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useNavigation, type StackNavigationProp } from 'nitro-ui-navigation'
import {
  createListDataSource,
  GestureRecognizerState,
  Keyboard,
  List,
  LongPressGestureRecognizer,
  TapGestureRecognizer,
  Text,
  TextInput,
  useKeyboardInset,
  useSafeAreaInsets,
  View,
  type ListItem,
  type ListRenderers,
} from 'nitro-ui-renderer'
import type { TextInput as NativeTextInput } from 'nitro-ui-renderer/hybrids'
import { formatNetworkError, zhermexApi } from '../api/client'
import type { SessionListItem, SessionSearchResult } from '../api/types'
import { GlassButton } from '../components/GlassButton'
import { useAuth } from '../context/AuthContext'
import type { ChatStackParamList } from '../navigation/types'
import { useTheme } from '../theme'

type SessionRowData = {
  session: SessionListItem
  subtitle: string
  relativeTime: string
}

type SessionRows = {
  heading: { label: string }
  session: SessionRowData
  searchResult: SessionSearchResult
  empty: { message: string }
}

function formatRelativeTime(iso: string): string {
  const timestamp = Date.parse(iso)
  if (Number.isNaN(timestamp)) return ''
  const diffSec = Math.max(0, Math.floor((Date.now() - timestamp) / 1000))
  if (diffSec < 60) return 'now'
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m`
  if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h`
  return `${Math.floor(diffSec / 86400)}d`
}

function bucketLabel(iso: string): string {
  const timestamp = Date.parse(iso)
  if (Number.isNaN(timestamp)) return 'Older'
  const now = new Date()
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()
  const startOfYesterday = startOfToday - 86_400_000
  const startOfWeek = startOfToday - 7 * 86_400_000

  if (timestamp >= startOfToday) return 'Today'
  if (timestamp >= startOfYesterday) return 'Yesterday'
  if (timestamp >= startOfWeek) return 'Previous 7 days'
  return 'Older'
}

function groupSessions(items: SessionListItem[]): ListItem<SessionRows>[] {
  if (items.length === 0) {
    return [
      {
        type: 'empty',
        key: 'empty-sessions',
        data: { message: 'No conversations yet. Tap New chat to start.' },
      },
    ]
  }

  const rows: ListItem<SessionRows>[] = []
  let currentBucket: string | null = null

  for (const session of items) {
    const label = bucketLabel(session.updated_at)
    if (label !== currentBucket) {
      currentBucket = label
      rows.push({
        type: 'heading',
        key: `heading-${label}`,
        data: { label },
      })
    }
    const subtitle = session.is_running
      ? 'Running…'
      : session.source === 'cron'
        ? 'Scheduled cron'
        : session.model_override
          ? session.model_override
          : session.summary
            ? 'Compacted chat'
            : 'Chat'
    rows.push({
      type: 'session',
      key: session.id,
      data: {
        session,
        subtitle,
        relativeTime: formatRelativeTime(session.updated_at),
      },
    })
  }

  return rows
}

function SessionRowCard({
  row,
  onOpen,
  onActions,
}: {
  row: SessionRowData
  onOpen: (session: SessionListItem) => void
  onActions: (session: SessionListItem) => void
}) {
  const { colors } = useTheme()
  const { session, subtitle, relativeTime } = row
  const sessionRef = useRef(session)
  sessionRef.current = session
  const onOpenRef = useRef(onOpen)
  onOpenRef.current = onOpen
  const onActionsRef = useRef(onActions)
  onActionsRef.current = onActions

  const rowGestures = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => onOpenRef.current(sessionRef.current)

    const longPress = new LongPressGestureRecognizer()
    longPress.minimumPressDuration = 0.45
    longPress.onLongPress = (recognizer) => {
      if (recognizer.state === GestureRecognizerState.Began) {
        onActionsRef.current(sessionRef.current)
      }
    }
    return [tap, longPress]
  }, [])

  const menuTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => onActionsRef.current(sessionRef.current)
    return [tap]
  }, [])

  return (
    <View layout={{ paddingHorizontal: 16, paddingVertical: 4 }}>
      <View
        layout={{
          paddingLeft: 14,
          paddingRight: 8,
          paddingVertical: 12,
          borderWidth: 1,
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 8,
        }}
        style={{
          background: colors.surface,
          borderColor: colors.border,
          cornerRadius: 14,
        }}
      >
        <View layout={{ flex: 1 }} gestureRecognizers={rowGestures}>
          <View layout={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
            {session.is_running ? (
              <View
                layout={{ width: 8, height: 8 }}
                style={{ background: colors.success, cornerRadius: 4 }}
              />
            ) : null}
            <Text
              fontSize={16}
              fontWeight="semibold"
              color={colors.text}
              numberOfLines={1}
              layout={{ flex: 1 }}
            >
              {session.title || 'Untitled session'}
            </Text>
          </View>
          <View layout={{ flexDirection: 'row', alignItems: 'center', gap: 8, marginTop: 3 }}>
            <Text fontSize={13} color={colors.textMuted} numberOfLines={1} layout={{ flex: 1 }}>
              {subtitle}
            </Text>
            <Text fontSize={12} color={colors.textMuted}>
              {relativeTime}
            </Text>
          </View>
        </View>

        <View
          layout={{
            paddingHorizontal: 10,
            paddingVertical: 8,
            alignItems: 'center',
            justifyContent: 'center',
          }}
          gestureRecognizers={menuTap}
        >
          <Text fontSize={16} fontWeight="bold" color={colors.textMuted}>
            ⋯
          </Text>
        </View>
      </View>
    </View>
  )
}

function SearchResultCard({
  result,
  onOpen,
}: {
  result: SessionSearchResult
  onOpen: (sessionId: string, title: string) => void
}) {
  const { colors } = useTheme()
  const tap = useMemo(() => {
    const gesture = new TapGestureRecognizer()
    gesture.onTap = () => onOpen(result.session_id, result.session_title || 'Chat')
    return [gesture]
  }, [onOpen, result.session_id, result.session_title])

  const cleanSnippet = result.snippet.replace(/<\/?mark>/g, '').trim()

  return (
    <View layout={{ paddingHorizontal: 16, paddingVertical: 4 }}>
      <View
        layout={{ paddingHorizontal: 14, paddingVertical: 12, borderWidth: 1 }}
        style={{
          background: colors.surface,
          borderColor: colors.border,
          cornerRadius: 14,
        }}
        gestureRecognizers={tap}
      >
        <Text fontSize={15} fontWeight="semibold" color={colors.text} numberOfLines={1}>
          {result.session_title || 'Untitled session'}
        </Text>
        <Text
          fontSize={13}
          lineHeight={18}
          color={colors.textMuted}
          numberOfLines={2}
          layout={{ marginTop: 4 }}
        >
          {cleanSnippet}
        </Text>
      </View>
    </View>
  )
}

function createSessionsSource() {
  return createListDataSource<SessionRows>({
    isContentEqualByType: {
      heading: (a, b) => a.data.label === b.data.label,
      session: (a, b) =>
        a.data.session.id === b.data.session.id &&
        a.data.session.title === b.data.session.title &&
        a.data.session.is_running === b.data.session.is_running &&
        a.data.subtitle === b.data.subtitle &&
        a.data.relativeTime === b.data.relativeTime,
      searchResult: (a, b) =>
        a.data.message_id === b.data.message_id && a.data.snippet === b.data.snippet,
      empty: (a, b) => a.data.message === b.data.message,
    },
  })
}

export function SessionsScreen() {
  const insets = useSafeAreaInsets()
  const keyboardInset = useKeyboardInset()
  const { colors } = useTheme()
  const navigation = useNavigation<StackNavigationProp<ChatStackParamList>>()
  const { activeProfile, profileVersion } = useAuth()

  const [dataSource] = useState(createSessionsSource)
  const [refreshing, setRefreshing] = useState(false)
  const [includeCrons, setIncludeCrons] = useState(true)
  const [hasRunningSession, setHasRunningSession] = useState(false)
  const [searchQuery, setSearchQuery] = useState('')
  const [error, setError] = useState<string | null>(null)
  const searchInputRef = useRef<NativeTextInput | null>(null)

  const trimmedQuery = searchQuery.trim()
  const isSearching = trimmedQuery.length > 0
  const showSearchDismiss = isSearching || keyboardInset > 0

  const loadSessions = useCallback(
    async (silent = false) => {
      if (!silent) setRefreshing(true)
      setError(null)
      try {
        const items = await zhermexApi.listSessions(60, includeCrons)
        setHasRunningSession(items.some((s) => s.is_running))
        dataSource.replaceData(groupSessions(items))
      } catch (err) {
        setError(formatNetworkError(err))
      } finally {
        if (!silent) setRefreshing(false)
      }
    },
    [dataSource, includeCrons],
  )

  const runSearch = useCallback(
    async (query: string) => {
      setRefreshing(true)
      setError(null)
      try {
        const results = await zhermexApi.searchSessions(query, 25)
        if (results.length === 0) {
          dataSource.replaceData([
            {
              type: 'empty',
              key: 'empty-search',
              data: { message: `No messages matching "${query}".` },
            },
          ])
        } else {
          dataSource.replaceData([
            {
              type: 'heading',
              key: 'heading-search',
              data: { label: `Search results (${results.length})` },
            },
            ...results.map((r) => ({
              type: 'searchResult' as const,
              key: `${r.session_id}-${r.message_id}`,
              data: r,
            })),
          ])
        }
      } catch (err) {
        setError(formatNetworkError(err))
      } finally {
        setRefreshing(false)
      }
    },
    [dataSource],
  )

  useEffect(() => {
    if (isSearching) {
      const timer = setTimeout(() => {
        void runSearch(trimmedQuery)
      }, 220)
      return () => clearTimeout(timer)
    }
    void loadSessions()
    return undefined
  }, [isSearching, loadSessions, profileVersion, runSearch, trimmedQuery])

  useEffect(() => {
    const unsubscribe = navigation.addListener('focus', () => {
      if (isSearching) {
        void runSearch(trimmedQuery)
      } else {
        void loadSessions(true)
      }
    })
    return unsubscribe
  }, [isSearching, loadSessions, navigation, runSearch, trimmedQuery])

  useEffect(() => {
    if (!hasRunningSession || isSearching) return
    const interval = setInterval(() => {
      void loadSessions(true)
    }, 4000)
    return () => clearInterval(interval)
  }, [hasRunningSession, isSearching, loadSessions])

  const openSession = useCallback(
    (session: SessionListItem) => {
      void Keyboard.dismiss()
      navigation.push('Chat', {
        sessionId: session.id,
        title: session.title || 'Chat',
      })
    },
    [navigation],
  )

  const openSessionById = useCallback(
    (sessionId: string, title: string) => {
      void Keyboard.dismiss()
      navigation.push('Chat', { sessionId, title })
    },
    [navigation],
  )

  const openSessionActions = useCallback(
    (session: SessionListItem) => {
      void Keyboard.dismiss()
      navigation.push('SessionActions', {
        sessionId: session.id,
        title: session.title || 'Untitled session',
        fromChat: false,
      })
    },
    [navigation],
  )

  const openNewChat = useCallback(() => {
    void Keyboard.dismiss()
    navigation.push('Chat', {
      sessionId: undefined,
      title: 'New chat',
    })
  }, [navigation])

  const clearSearchTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => {
      setSearchQuery('')
      searchInputRef.current?.setText('')
      void Keyboard.dismiss()
    }
    return [tap]
  }, [])

  const toggleCronsTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => setIncludeCrons((prev) => !prev)
    return [tap]
  }, [])

  const renderers = useMemo<ListRenderers<SessionRows>>(
    () => ({
      heading: ({ item }) => (
        <View layout={{ paddingHorizontal: 18, paddingTop: 14, paddingBottom: 4 }}>
          <Text fontSize={12} fontWeight="semibold" color={colors.textMuted}>
            {item.data.label.toUpperCase()}
          </Text>
        </View>
      ),
      session: ({ item }) => (
        <SessionRowCard
          row={item.data}
          onOpen={openSession}
          onActions={openSessionActions}
        />
      ),
      searchResult: ({ item }) => (
        <SearchResultCard result={item.data} onOpen={openSessionById} />
      ),
      empty: ({ item }) => (
        <View layout={{ paddingHorizontal: 28, paddingVertical: 64, alignItems: 'center' }}>
          <Text fontSize={15} color={colors.textMuted} textAlign="center">
            {item.data.message}
          </Text>
        </View>
      ),
    }),
    [colors.textMuted, openSession, openSessionActions, openSessionById],
  )

  const refreshControl = useMemo(
    () => ({
      refreshing,
      onRefresh: () => {
        if (isSearching) {
          void runSearch(trimmedQuery)
        } else {
          void loadSessions()
        }
      },
    }),
    [isSearching, loadSessions, refreshing, runSearch, trimmedQuery],
  )

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <View
        layout={{
          paddingTop: insets.top + 12,
          paddingBottom: 12,
          paddingHorizontal: 16,
          gap: 10,
        }}
        style={{ background: colors.background }}
      >
        <View
          layout={{
            flexDirection: 'row',
            alignItems: 'center',
            justifyContent: 'space-between',
          }}
        >
          <View layout={{ flex: 1 }}>
            <Text fontSize={28} fontWeight="bold" color={colors.text}>
              Chats
            </Text>
            {activeProfile ? (
              <Text fontSize={13} color={colors.textMuted} layout={{ marginTop: 2 }}>
                {`Profile · ${activeProfile.display_name}`}
              </Text>
            ) : null}
          </View>
          <GlassButton label="New chat" compact variant="primary" onPress={openNewChat} />
        </View>

        <View layout={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <TextInput
            ref={searchInputRef}
            placeholder="Search conversations…"
            layout={{
              flex: 1,
              height: 40,
              paddingHorizontal: 12,
              borderWidth: 1,
            }}
            style={{
              background: colors.surface,
              borderColor: colors.border,
              cornerRadius: 12,
            }}
            onTextChanged={(c) => setSearchQuery(c.text)}
          />

          {showSearchDismiss ? (
            <View
              layout={{
                width: 40,
                height: 40,
                alignItems: 'center',
                justifyContent: 'center',
                borderWidth: 1,
              }}
              style={{
                background: colors.surfaceMuted,
                borderColor: colors.border,
                cornerRadius: 12,
              }}
              gestureRecognizers={clearSearchTap}
            >
              <Text fontSize={15} fontWeight="semibold" color={colors.text}>
                ✕
              </Text>
            </View>
          ) : (
            <View
              layout={{ paddingHorizontal: 10, paddingVertical: 9, borderWidth: 1 }}
              style={{
                background: includeCrons ? colors.surface : colors.surfaceMuted,
                borderColor: colors.border,
                cornerRadius: 12,
              }}
              gestureRecognizers={toggleCronsTap}
            >
              <Text fontSize={13} fontWeight="medium" color={colors.textMuted}>
                {includeCrons ? 'All' : 'No crons'}
              </Text>
            </View>
          )}
        </View>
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
          <Text fontSize={13} color={colors.error}>
            {error}
          </Text>
        </View>
      ) : null}

      <List
        dataSource={dataSource}
        renderers={renderers}
        estimatedItemSize={78}
        contentPadding={{ top: 4, bottom: insets.bottom + 96 }}
        refreshControl={refreshControl}
        layout={{ flex: 1 }}
      />
    </View>
  )
}
