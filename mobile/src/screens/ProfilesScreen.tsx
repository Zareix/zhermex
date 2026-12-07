import { useCallback, useMemo, useRef, useState } from 'react'
import {
  Keyboard,
  ScrollView,
  ScrollViewContent,
  TapGestureRecognizer,
  Text,
  TextInput,
  useKeyboardInset,
  useSafeAreaInsets,
  View,
} from 'nitro-ui-renderer'
import type { TextInput as NativeTextInput } from 'nitro-ui-renderer/hybrids'
import { formatNetworkError, zhermexApi } from '../api/client'
import type { ProfileRecord } from '../api/types'
import { GlassButton } from '../components/GlassButton'
import { useAuth } from '../context/AuthContext'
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
    const g = new TapGestureRecognizer()
    g.onTap = () => onSelect(profile.slug)
    return [g]
  }, [onSelect, profile.slug])

  return (
    <View>
      <View
        layout={{
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'space-between',
          paddingVertical: 13,
        }}
        gestureRecognizers={tap}
      >
        <View layout={{ flex: 1 }}>
          <Text fontSize={16} fontWeight={selected ? 'semibold' : 'regular'} color={colors.text} numberOfLines={1} iosRenderer="core-text">
            {profile.display_name}
          </Text>
          <Text fontSize={13} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text" layout={{ marginTop: 2 }}>
            {profile.slug}
          </Text>
        </View>
        <Text fontSize={14} fontWeight="semibold" color={selected ? colors.success : colors.textMuted} numberOfLines={1} iosRenderer="core-text">
          {selected ? 'Active' : 'Select'}
        </Text>
      </View>
      {isLast ? null : <View layout={{ height: 1 }} style={{ background: colors.border }} />}
    </View>
  )
}

export function ProfilesScreen() {
  const insets = useSafeAreaInsets()
  const keyboardInset = useKeyboardInset()
  const { colors } = useTheme()
  const { profiles, activeProfile, switchProfile, refreshProfiles } = useAuth()

  const [slug, setSlug] = useState('')
  const [displayName, setDisplayName] = useState('')
  const [creating, setCreating] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [flash, setFlash] = useState<string | null>(null)
  const slugRef = useRef<NativeTextInput | null>(null)
  const nameRef = useRef<NativeTextInput | null>(null)

  const handleCreate = useCallback(async () => {
    const cleanSlug = slug.trim().toLowerCase()
    const cleanName = displayName.trim() || cleanSlug
    if (cleanSlug.length === 0) {
      setError('Profile slug is required (e.g. work, personal).')
      return
    }
    await Keyboard.dismiss()
    setCreating(true)
    setError(null)
    setFlash(null)
    try {
      const created = await zhermexApi.createProfile({
        slug: cleanSlug,
        display_name: cleanName,
      })
      await refreshProfiles()
      setSlug('')
      setDisplayName('')
      slugRef.current?.setText('')
      nameRef.current?.setText('')
      setFlash(`Created profile "${created.display_name}".`)
    } catch (err) {
      setError(formatNetworkError(err))
    } finally {
      setCreating(false)
    }
  }, [displayName, refreshProfiles, slug])

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <ScrollView layout={{ flex: 1 }} contentInsetAdjustmentBehavior="automatic">
        <ScrollViewContent
          layout={{
            paddingHorizontal: 16,
            paddingTop: 14,
            paddingBottom: insets.bottom + keyboardInset + 96,
            gap: 18,
          }}
        >
          <View
            layout={{ paddingHorizontal: 16, paddingVertical: 8, borderWidth: 1 }}
            style={{
              background: colors.surface,
              borderColor: colors.border,
              cornerRadius: 16,
            }}
          >
            {profiles.map((p, idx) => (
              <ProfileRow
                key={p.id}
                profile={p}
                selected={activeProfile?.slug === p.slug}
                isLast={idx === profiles.length - 1}
                onSelect={(s) => void switchProfile(s)}
              />
            ))}
          </View>

          <View
            layout={{ padding: 16, borderWidth: 1, gap: 12 }}
            style={{
              background: colors.surface,
              borderColor: colors.border,
              cornerRadius: 16,
            }}
          >
            <Text fontSize={12} fontWeight="semibold" color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
              CREATE NEW PROFILE
            </Text>
            <TextInput
              ref={slugRef}
              placeholder="Slug (e.g. work)"
              layout={{ paddingHorizontal: 12, height: 42, borderWidth: 1 }}
              style={{
                background: colors.surfaceMuted,
                borderColor: colors.border,
                cornerRadius: 10,
              }}
              onTextChanged={(c) => setSlug(c.text)}
            />
            <TextInput
              ref={nameRef}
              placeholder="Display name (e.g. Work)"
              layout={{ paddingHorizontal: 12, height: 42, borderWidth: 1 }}
              style={{
                background: colors.surfaceMuted,
                borderColor: colors.border,
                cornerRadius: 10,
              }}
              onTextChanged={(c) => setDisplayName(c.text)}
            />
            <GlassButton
              label={creating ? 'Creating…' : 'Create profile'}
              variant="primary"
              fullWidth
              disabled={creating}
              onPress={() => void handleCreate()}
            />
          </View>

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
