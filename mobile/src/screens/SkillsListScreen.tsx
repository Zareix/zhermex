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
import type { SkillInfo } from '../api/types'
import { GlassButton } from '../components/GlassButton'
import { useAuth } from '../context/AuthContext'
import type { SettingsStackParamList } from '../navigation/types'
import { useTheme } from '../theme'

type SkillRows = {
  skill: SkillInfo
  empty: { message: string }
}

function SkillRow({
  skill,
  onOpen,
}: {
  skill: SkillInfo
  onOpen: (skill: SkillInfo) => void
}) {
  const { colors } = useTheme()
  const skillRef = useRef(skill)
  skillRef.current = skill
  const onOpenRef = useRef(onOpen)
  onOpenRef.current = onOpen

  const tap = useMemo(() => {
    const g = new TapGestureRecognizer()
    g.onTap = () => onOpenRef.current(skillRef.current)
    return [g]
  }, [])

  return (
    <View layout={{ paddingHorizontal: 16, paddingVertical: 5 }}>
      <View
        layout={{
          paddingHorizontal: 14,
          paddingVertical: 13,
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
        gestureRecognizers={tap}
      >
        <View layout={{ flex: 1 }}>
          <Text fontSize={16} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
            {skill.name || skill.slug}
          </Text>
          {skill.description ? (
            <Text
              fontSize={13}
              lineHeight={18}
              color={colors.textMuted}
              numberOfLines={2}
              iosRenderer="label"
              layout={{ marginTop: 3 }}
            >
              {skill.description}
            </Text>
          ) : null}
        </View>
        <Text fontSize={16} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
          ›
        </Text>
      </View>
    </View>
  )
}

function createSkillsSource() {
  return createListDataSource<SkillRows>({
    isContentEqualByType: {
      skill: (a, b) =>
        a.data.slug === b.data.slug &&
        a.data.name === b.data.name &&
        a.data.description === b.data.description,
      empty: (a, b) => a.data.message === b.data.message,
    },
  })
}

export function SkillsListScreen() {
  const insets = useSafeAreaInsets()
  const { colors } = useTheme()
  const navigation = useNavigation<StackNavigationProp<SettingsStackParamList>>()
  const { profileVersion } = useAuth()

  const [dataSource] = useState(createSkillsSource)
  const [refreshing, setRefreshing] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const loadSkills = useCallback(
    async (silent = false) => {
      if (!silent) setRefreshing(true)
      setError(null)
      try {
        const items = await zhermexApi.listSkills()
        if (items.length === 0) {
          dataSource.replaceData([
            {
              type: 'empty',
              key: 'empty-skills',
              data: { message: 'No skills in this profile yet. Tap New skill to create one.' },
            },
          ])
        } else {
          dataSource.replaceData(
            items.map((skill) => ({
              type: 'skill' as const,
              key: skill.slug,
              data: skill,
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
    void loadSkills()
  }, [loadSkills, profileVersion])

  useEffect(() => {
    return navigation.addListener('focus', () => {
      void loadSkills(true)
    })
  }, [loadSkills, navigation])

  const openSkill = useCallback(
    (skill: SkillInfo) => {
      navigation.push('SkillEditor', { slug: skill.slug, name: skill.name || skill.slug })
    },
    [navigation],
  )

  const renderers = useMemo<ListRenderers<SkillRows>>(
    () => ({
      skill: ({ item }) => <SkillRow skill={item.data} onOpen={openSkill} />,
      empty: ({ item }) => (
        <View layout={{ paddingHorizontal: 28, paddingVertical: 56, alignItems: 'center' }}>
          <Text fontSize={15} lineHeight={21} color={colors.textMuted} textAlign="center" iosRenderer="label">
            {item.data.message}
          </Text>
        </View>
      ),
    }),
    [colors.textMuted, openSkill],
  )

  const refreshControl = useMemo(
    () => ({
      refreshing,
      onRefresh: () => void loadSkills(),
    }),
    [loadSkills, refreshing],
  )

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <View
        layout={{
          paddingTop: insets.top + 8,
          paddingBottom: 10,
          paddingHorizontal: 16,
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'space-between',
        }}
      >
        <Text fontSize={13} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
          agentskills.io · SKILL.md
        </Text>
        <GlassButton
          label="New skill"
          compact
          variant="primary"
          onPress={() => navigation.push('SkillEditor', { slug: undefined, name: 'New skill' })}
        />
      </View>

      <View layout={{ height: 1 }} style={{ background: colors.border }} />

      {error ? (
        <View layout={{ paddingHorizontal: 16, paddingTop: 10 }}>
          <Text fontSize={13} color={colors.error} iosRenderer="label">
            {error}
          </Text>
        </View>
      ) : null}

      <List
        dataSource={dataSource}
        renderers={renderers}
        estimatedItemSize={74}
        contentPadding={{ top: 8, bottom: insets.bottom + 96 }}
        refreshControl={refreshControl}
        layout={{ flex: 1 }}
      />
    </View>
  )
}
