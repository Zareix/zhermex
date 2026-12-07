import { useMemo } from 'react'
import { useNavigation, type StackNavigationProp } from 'nitro-ui-navigation'
import {
  ScrollView,
  ScrollViewContent,
  TapGestureRecognizer,
  Text,
  useSafeAreaInsets,
  View,
} from 'nitro-ui-renderer'
import type { ProfileRecord } from '../api/types'
import { useAuth } from '../context/AuthContext'
import type { ChatStackParamList } from '../navigation/types'
import { useTheme } from '../theme'

function ProfileRow({
  profile,
  selected,
  isLast,
  onSelect,
}: {
  profile: ProfileRecord
  selected: boolean
  isLast: boolean
  onSelect: (slug: string) => void
}) {
  const { colors } = useTheme()
  const tap = useMemo(() => {
    const gesture = new TapGestureRecognizer()
    gesture.onTap = () => onSelect(profile.slug)
    return [gesture]
  }, [onSelect, profile.slug])

  return (
    <View>
      <View
        layout={{
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'space-between',
          paddingVertical: 14,
          paddingHorizontal: 16,
        }}
        gestureRecognizers={tap}
      >
        <View layout={{ flex: 1 }}>
          <Text
            fontSize={16}
            fontWeight={selected ? 'semibold' : 'regular'}
            color={colors.text}
            numberOfLines={1}
            iosRenderer="core-text"
          >
            {profile.display_name}
          </Text>
          <Text fontSize={13} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text" layout={{ marginTop: 2 }}>
            {profile.slug}
          </Text>
        </View>
        <Text
          fontSize={14}
          fontWeight="semibold"
          color={selected ? colors.success : colors.textMuted}
          numberOfLines={1}
          iosRenderer="core-text"
        >
          {selected ? 'Active' : 'Switch'}
        </Text>
      </View>
      {isLast ? null : <View layout={{ height: 1 }} style={{ background: colors.border }} />}
    </View>
  )
}

export function ProfileSwitcherSheet() {
  const insets = useSafeAreaInsets()
  const { colors } = useTheme()
  const navigation = useNavigation<StackNavigationProp<ChatStackParamList>>()
  const { profiles, activeProfile, switchProfile } = useAuth()

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <View layout={{ paddingTop: 20, paddingHorizontal: 16, paddingBottom: 12 }}>
        <Text fontSize={22} fontWeight="bold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
          Switch profile
        </Text>
        <Text fontSize={13} color={colors.textMuted} iosRenderer="label" layout={{ marginTop: 2 }}>
          Chats, crons and settings follow the active profile.
        </Text>
      </View>

      <ScrollView layout={{ flex: 1 }} contentInsetAdjustmentBehavior="automatic">
        <ScrollViewContent
          layout={{ paddingHorizontal: 16, paddingBottom: insets.bottom + 24 }}
        >
          <View
            layout={{ borderWidth: 1 }}
            style={{
              background: colors.surface,
              borderColor: colors.border,
              cornerRadius: 16,
            }}
          >
            {profiles.map((profile, idx) => (
              <ProfileRow
                key={profile.id}
                profile={profile}
                selected={activeProfile?.slug === profile.slug}
                isLast={idx === profiles.length - 1}
                onSelect={(slug) => {
                  if (slug !== activeProfile?.slug) {
                    void switchProfile(slug)
                  }
                  navigation.goBack()
                }}
              />
            ))}
          </View>
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
