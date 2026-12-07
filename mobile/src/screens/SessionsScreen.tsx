import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { isLiquidGlassSupported, LiquidGlassView } from 'nitro-ui-glass'
import { useNavigation, type StackNavigationProp } from 'nitro-ui-navigation'
import {
  createListDataSource,
  GestureRecognizerState,
  Image,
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
import closeIcon from '../assets/icons/close.svg'
import composeIcon from '../assets/icons/compose.svg'
import filterIcon from '../assets/icons/filter.svg'
import searchIcon from '../assets/icons/search.svg'
import { useAuth } from '../context/AuthContext'
import type { ChatStackParamList } from '../navigation/types'
import { useTheme } from '../theme'

const STALE_SESSION_MS = 24 * 60 * 60 * 1000

type SessionAvatarState = 'working' | 'default' | 'sleeping'

function sessionAvatarState(session: SessionListItem, nowMs: number): SessionAvatarState {
  if (session.is_running) return 'working'
  const updatedAt = Date.parse(session.updated_at)
  if (!Number.isNaN(updatedAt) && nowMs - updatedAt > STALE_SESSION_MS) {
    return 'sleeping'
  }
  return 'default'
}

type SessionRowData = {
  session: SessionListItem
  avatarState: SessionAvatarState
  subtitle: string
  relativeTime: string
  showDivider: boolean
}

type SearchResultRowData = {
  result: SessionSearchResult
  snippet: string
  showDivider: boolean
}

type SessionRows = {
  heading: { label: string }
  session: SessionRowData
  searchResult: SearchResultRowData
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

function groupSessions(
  items: SessionListItem[],
  profileName: string,
): ListItem<SessionRows>[] {
  if (items.length === 0) {
    return [
      {
        type: 'empty',
        key: 'empty-sessions',
        data: { message: 'No conversations yet. Tap the compose button below to start.' },
      },
    ]
  }

  const rows: ListItem<SessionRows>[] = []
  const nowMs = Date.now()
  let currentBucket: string | null = null

  for (let i = 0; i < items.length; i += 1) {
    const session = items[i]
    if (!session) continue
    const label = bucketLabel(session.updated_at)
    if (label !== currentBucket) {
      currentBucket = label
      rows.push({
        type: 'heading',
        key: `heading-${label}`,
        data: { label },
      })
    }

    const next = items[i + 1]
    const nextBucket = next ? bucketLabel(next.updated_at) : null
    const showDivider = nextBucket === label

    const subtitle = session.is_running
      ? 'Running…'
      : session.source === 'cron'
        ? 'Scheduled cron'
        : session.model_override
          ? session.model_override
          : session.summary
            ? `${profileName} · Compacted`
            : profileName

    rows.push({
      type: 'session',
      key: session.id,
      data: {
        session,
        avatarState: sessionAvatarState(session, nowMs),
        subtitle,
        relativeTime: formatRelativeTime(session.updated_at),
        showDivider,
      },
    })
  }

  return rows
}

import { BotAvatarView } from 'app-botavatar'
import { profileAvatarOf } from '../lib/profileAvatar'
import type { ProfileAvatar } from '../api/types'

function SessionRow({
  row,
  onOpen,
  onActions,
  avatar,
}: {
  row: SessionRowData
  onOpen: (session: SessionListItem) => void
  onActions: (session: SessionListItem) => void
  avatar: ProfileAvatar
}) {
  const { colors } = useTheme()
  const { session, subtitle, relativeTime, showDivider } = row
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
    longPress.minimumPressDuration = 0.42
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
    <View>
      <View
        layout={{
          paddingLeft: 16,
          paddingRight: 10,
          paddingVertical: 11,
          flexDirection: 'row',
          alignItems: 'center',
          gap: 12,
        }}
      >
        <View
          layout={{
            flex: 1,
            flexDirection: 'row',
            alignItems: 'center',
            gap: 12,
          }}
          gestureRecognizers={rowGestures}
        >
          <View
            layout={{
              width: 38,
              height: 38,
              alignItems: 'center',
              justifyContent: 'center',
            }}
            style={{
              background: colors.surfaceMuted,
              cornerRadius: 11,
            }}
          >
            <BotAvatarView
              botType={avatar.bot}
              color={avatar.color}
              shading={avatar.shading}
              face={avatar.face}
              state={row.avatarState}
              size={30}
              layout={{ width: 30, height: 30 }}
            />
          </View>

          <View layout={{ flex: 1, gap: 2 }}>
            <Text fontSize={16} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
              {session.title || 'Untitled session'}
            </Text>
            <Text fontSize={13} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              {subtitle}
            </Text>
          </View>

          <View layout={{ alignItems: 'flex-end', gap: 4, minWidth: 36 }}>
            <Text fontSize={13} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              {relativeTime}
            </Text>
            {session.is_running ? (
              <View layout={{ flexDirection: 'row', alignItems: 'center', gap: 5 }}>
                <View
                  layout={{ width: 7, height: 7 }}
                  style={{ background: colors.accent, cornerRadius: 4 }}
                />
                <Text fontSize={11} fontWeight="medium" color={colors.accent} numberOfLines={1} iosRenderer="core-text">
                  Live
                </Text>
              </View>
            ) : null}
          </View>
        </View>

        <View
          layout={{
            paddingHorizontal: 6,
            paddingVertical: 8,
            alignItems: 'center',
            justifyContent: 'center',
          }}
          gestureRecognizers={menuTap}
        >
          <Text fontSize={15} fontWeight="bold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text" style={{ opacity: 0.6 }}>
            ⋯
          </Text>
        </View>
      </View>

      {showDivider ? (
        <View
          layout={{ height: 1, marginLeft: 66, marginRight: 16 }}
          style={{ background: colors.border, opacity: 0.55 }}
        />
      ) : null}
    </View>
  )
}

function SearchResultRow({
  row,
  onOpen,
}: {
  row: SearchResultRowData
  onOpen: (sessionId: string, title: string) => void
}) {
  const { colors } = useTheme()
  const resultRef = useRef(row.result)
  resultRef.current = row.result
  const onOpenRef = useRef(onOpen)
  onOpenRef.current = onOpen

  const tap = useMemo(() => {
    const gesture = new TapGestureRecognizer()
    gesture.onTap = () =>
      onOpenRef.current(resultRef.current.session_id, resultRef.current.session_title || 'Chat')
    return [gesture]
  }, [])

  return (
    <View>
      <View
        layout={{
          paddingHorizontal: 16,
          paddingVertical: 11,
          flexDirection: 'row',
          alignItems: 'flex-start',
          gap: 12,
        }}
        gestureRecognizers={tap}
      >
        <View
          layout={{
            width: 34,
            height: 34,
            marginTop: 2,
            alignItems: 'center',
            justifyContent: 'center',
          }}
          style={{
            background: colors.surfaceMuted,
            cornerRadius: 10,
          }}
        >
          <Image
            image={searchIcon}
            resizeMode="contain"
            style={{ tintColor: colors.textMuted }}
            layout={{ width: 16, height: 16 }}
          />
        </View>

        <View layout={{ flex: 1, gap: 3 }}>
          <Text fontSize={15} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
            {row.result.session_title || 'Untitled session'}
          </Text>
          <Text fontSize={13} lineHeight={18} color={colors.textMuted} numberOfLines={2} iosRenderer="label">
            {row.snippet}
          </Text>
        </View>
      </View>

      {row.showDivider ? (
        <View
          layout={{ height: 1, marginLeft: 62, marginRight: 16 }}
          style={{ background: colors.border, opacity: 0.55 }}
        />
      ) : null}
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
        a.data.avatarState === b.data.avatarState &&
        a.data.subtitle === b.data.subtitle &&
        a.data.relativeTime === b.data.relativeTime &&
        a.data.showDivider === b.data.showDivider,
      searchResult: (a, b) =>
        a.data.result.message_id === b.data.result.message_id &&
        a.data.snippet === b.data.snippet &&
        a.data.showDivider === b.data.showDivider,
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
  const [searchOpen, setSearchOpen] = useState(false)
  const [searchQuery, setSearchQuery] = useState('')
  const [error, setError] = useState<string | null>(null)

  const searchInputRef = useRef<NativeTextInput | null>(null)
  // Only the latest list/search response may replace the rows.
  const listRequestRef = useRef(0)
  const keyboardOpenRef = useRef(keyboardInset > 0)
  keyboardOpenRef.current = keyboardInset > 0

  const profileLabel = activeProfile?.display_name || 'Zhermex'
  const trimmedQuery = searchQuery.trim()
  const isSearching = trimmedQuery.length > 0
  const showSearchBar = searchOpen || isSearching

  const loadSessions = useCallback(
    async (silent = false) => {
      const requestId = ++listRequestRef.current
      if (!silent) setRefreshing(true)
      setError(null)
      try {
        const items = await zhermexApi.listSessions(60, includeCrons)
        if (requestId !== listRequestRef.current) return
        setHasRunningSession(items.some((s) => s.is_running))
        dataSource.replaceData(groupSessions(items, profileLabel))
      } catch (err) {
        if (requestId !== listRequestRef.current) return
        setError(formatNetworkError(err))
      } finally {
        // A silent refresh (focus listener / polling) shares listRequestRef: it
        // must still clear the spinner if it is the latest request, otherwise
        // `refreshing` stays true forever and pull-to-refresh stops responding.
        if (requestId === listRequestRef.current) setRefreshing(false)
      }
    },
    [dataSource, includeCrons, profileLabel],
  )

  const runSearch = useCallback(
    async (query: string) => {
      const requestId = ++listRequestRef.current
      setRefreshing(true)
      setError(null)
      try {
        const results = await zhermexApi.searchSessions(query, 25)
        if (requestId !== listRequestRef.current) return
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
              data: { label: `Results (${results.length})` },
            },
            ...results.map((result, idx) => ({
              type: 'searchResult' as const,
              key: `${result.session_id}-${result.message_id}`,
              data: {
                result,
                snippet: result.snippet.replace(/<\/?mark>/g, '').trim(),
                showDivider: idx < results.length - 1,
              },
            })),
          ])
        }
      } catch (err) {
        if (requestId !== listRequestRef.current) return
        setError(formatNetworkError(err))
      } finally {
        if (requestId === listRequestRef.current) setRefreshing(false)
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

  useEffect(() => {
    if (!searchOpen) return
    const timer = setTimeout(() => {
      searchInputRef.current?.focus()
    }, 50)
    return () => clearTimeout(timer)
  }, [searchOpen])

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

  const closeSearch = useCallback(() => {
    setSearchQuery('')
    searchInputRef.current?.setText('')
    setSearchOpen(false)
    void Keyboard.dismiss()
  }, [])

  const toggleSearchTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => {
      if (showSearchBar) {
        closeSearch()
      } else {
        setSearchOpen(true)
      }
    }
    return [tap]
  }, [closeSearch, showSearchBar])

  const clearSearchTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = closeSearch
    return [tap]
  }, [closeSearch])

  const toggleCronsTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => setIncludeCrons((prev) => !prev)
    return [tap]
  }, [])

  const newChatTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = openNewChat
    return [tap]
  }, [openNewChat])

  const profileChipTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => {
      void Keyboard.dismiss()
      navigation.push('ProfileSwitcher')
    }
    return [tap]
  }, [navigation])

  const dismissKeyboardTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.gestureRecognizerShouldBegin = () => keyboardOpenRef.current
    tap.onTap = () => {
      void Keyboard.dismiss()
    }
    return [tap]
  }, [])

  const renderers = useMemo<ListRenderers<SessionRows>>(
    () => ({
      heading: ({ item }) => (
        <View
          layout={{
            paddingHorizontal: 16,
            paddingTop: 14,
            paddingBottom: 6,
            flexDirection: 'row',
            alignItems: 'center',
            gap: 10,
          }}
        >
          <Text fontSize={13} fontWeight="medium" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
            {item.data.label}
          </Text>
          <View
            layout={{ flex: 1, height: 1 }}
            style={{ background: colors.border, opacity: 0.65 }}
          />
        </View>
      ),
      session: ({ item }) => (
        <SessionRow
          row={item.data}
          onOpen={openSession}
          onActions={openSessionActions}
          avatar={profileAvatarOf(activeProfile)}
        />
      ),
      searchResult: ({ item }) => <SearchResultRow row={item.data} onOpen={openSessionById} />,
      empty: ({ item }) => (
        <View layout={{ paddingHorizontal: 28, paddingVertical: 72, alignItems: 'center' }}>
          <Text fontSize={15} color={colors.textMuted} textAlign="center" iosRenderer="label">
            {item.data.message}
          </Text>
        </View>
      ),
    }),
    [colors.border, colors.textMuted, openSession, openSessionActions, openSessionById],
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

  const glassFallback = isLiquidGlassSupported ? undefined : colors.surface
  const filterActive = !includeCrons

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <View
        layout={{
          paddingTop: insets.top + 8,
          paddingBottom: showSearchBar ? 10 : 4,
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
            <Text fontSize={28} fontWeight="bold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
              Chats
            </Text>
            <View layout={{ flexDirection: 'row', alignItems: 'center', gap: 6, marginTop: 2 }}>
              <View
                layout={{
                  flexDirection: 'row',
                  alignItems: 'center',
                  gap: 5,
                  paddingHorizontal: 8,
                  paddingVertical: 3,
                  alignSelf: 'flex-start',
                }}
                style={{ background: colors.surfaceMuted, cornerRadius: 12 }}
                gestureRecognizers={profileChipTap}
              >
                <Text fontSize={12} fontWeight="medium" color={colors.text} numberOfLines={1} iosRenderer="core-text">
                  {activeProfile?.display_name ?? 'Profile'}
                </Text>
                <Text fontSize={10} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  ▾
                </Text>
              </View>
              {filterActive && (
                <Text fontSize={12} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  Crons hidden
                </Text>
              )}
            </View>
          </View>

          <View layout={{ flexDirection: 'row', alignItems: 'center', gap: 10 }}>
            <LiquidGlassView
              interactive
              tintColor={filterActive ? colors.accent : undefined}
              style={{
                cornerRadius: 21,
                background: isLiquidGlassSupported
                  ? filterActive
                    ? colors.accent
                    : undefined
                  : filterActive
                    ? colors.accent
                    : colors.surface,
              }}
              layout={{
                width: 42,
                height: 42,
                alignItems: 'center',
                justifyContent: 'center',
              }}
              gestureRecognizers={toggleCronsTap}
            >
              <Image
                image={filterIcon}
                resizeMode="contain"
                style={{ tintColor: filterActive ? colors.accentText : colors.text }}
                layout={{ width: 20, height: 20 }}
              />
            </LiquidGlassView>

            <LiquidGlassView
              interactive
              tintColor={showSearchBar ? colors.accent : undefined}
              style={{
                cornerRadius: 21,
                background: isLiquidGlassSupported
                  ? showSearchBar
                    ? colors.accent
                    : undefined
                  : showSearchBar
                    ? colors.accent
                    : colors.surface,
              }}
              layout={{
                width: 42,
                height: 42,
                alignItems: 'center',
                justifyContent: 'center',
              }}
              gestureRecognizers={toggleSearchTap}
            >
              <Image
                image={searchIcon}
                resizeMode="contain"
                style={{ tintColor: showSearchBar ? colors.accentText : colors.text }}
                layout={{ width: 19, height: 19 }}
              />
            </LiquidGlassView>
          </View>
        </View>

        {showSearchBar ? (
          <LiquidGlassView
            effect="regular"
            style={{
              cornerRadius: 22,
              background: glassFallback,
            }}
            layout={{
              height: 44,
              paddingLeft: 14,
              paddingRight: 8,
              flexDirection: 'row',
              alignItems: 'center',
              gap: 8,
            }}
          >
            <Image
              image={searchIcon}
              resizeMode="contain"
              style={{ tintColor: colors.textMuted }}
              layout={{ width: 16, height: 16 }}
            />
            <TextInput
              ref={searchInputRef}
              placeholder="Search conversations…"
              layout={{
                flex: 1,
                height: 36,
              }}
              onTextChanged={(c) => setSearchQuery(c.text)}
            />
            <View
              layout={{
                width: 28,
                height: 28,
                alignItems: 'center',
                justifyContent: 'center',
              }}
              style={{
                background: colors.surfaceMuted,
                cornerRadius: 14,
              }}
              gestureRecognizers={clearSearchTap}
            >
              <Image
                image={closeIcon}
                resizeMode="contain"
                style={{ tintColor: colors.text }}
                layout={{ width: 12, height: 12 }}
              />
            </View>
          </LiquidGlassView>
        ) : null}
      </View>

      {error ? (
        <View
          layout={{ marginHorizontal: 16, marginTop: 6, padding: 12, borderWidth: 1 }}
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
        estimatedItemSize={64}
        contentPadding={{ top: 2, bottom: insets.bottom + 104 }}
        refreshControl={refreshControl}
        gestureRecognizers={dismissKeyboardTap}
        layout={{ flex: 1 }}
      />

      {keyboardInset === 0 ? (
        <View
          layout={{
            position: 'absolute',
            right: 18,
            bottom: insets.bottom + 14,
          }}
        >
          <LiquidGlassView
            effect="regular"
            interactive
            style={{
              cornerRadius: 28,
              background: glassFallback,
            }}
            layout={{
              width: 56,
              height: 56,
              alignItems: 'center',
              justifyContent: 'center',
            }}
            gestureRecognizers={newChatTap}
          >
            <Image
              image={composeIcon}
              resizeMode="contain"
              style={{ tintColor: colors.text }}
              layout={{ width: 24, height: 24 }}
            />
          </LiquidGlassView>
        </View>
      ) : null}
    </View>
  )
}
