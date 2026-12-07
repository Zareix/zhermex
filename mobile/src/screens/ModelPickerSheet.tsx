import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useNavigation, type StackNavigationProp } from 'nitro-ui-navigation'
import {
  createListDataSource,
  Keyboard,
  List,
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
import type { ProviderModelInfo } from '../api/types'
import { chatBridge } from '../lib/chatBridge'
import type { ChatStackParamList } from '../navigation/types'
import { useTheme } from '../theme'

interface ModelPickerSheetProps {
  route: {
    params: ChatStackParamList['ModelPicker']
  }
}

type ModelRow = {
  option: {
    id: string | null
    title: string
    subtitle: string
    selected: boolean
  }
  empty: { message: string }
}

function ModelOptionRow({
  option,
  onSelect,
}: {
  option: ModelRow['option']
  onSelect: (modelId: string | null) => void
}) {
  const { colors } = useTheme()
  const optionIdRef = useRef(option.id)
  optionIdRef.current = option.id
  const onSelectRef = useRef(onSelect)
  onSelectRef.current = onSelect

  const tap = useMemo(() => {
    const gesture = new TapGestureRecognizer()
    gesture.onTap = () => onSelectRef.current(optionIdRef.current)
    return [gesture]
  }, [])

  return (
    <View layout={{ paddingHorizontal: 16, paddingVertical: 4 }}>
      <View
        layout={{
          paddingHorizontal: 14,
          paddingVertical: 12,
          borderWidth: 1,
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 10,
        }}
        style={{
          background: colors.surface,
          borderColor: option.selected ? colors.accent : colors.border,
          cornerRadius: 12,
        }}
        gestureRecognizers={tap}
      >
        <View layout={{ flex: 1 }}>
          <Text fontSize={15} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
            {option.title}
          </Text>
          {option.subtitle.length > 0 ? (
            <Text fontSize={12} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text" layout={{ marginTop: 2 }}>
              {option.subtitle}
            </Text>
          ) : null}
        </View>
        {option.selected ? (
          <Text fontSize={13} fontWeight="semibold" color={colors.success} numberOfLines={1} iosRenderer="core-text">
            Active
          </Text>
        ) : null}
      </View>
    </View>
  )
}

function createModelSource() {
  return createListDataSource<ModelRow>({
    isContentEqualByType: {
      option: (a, b) =>
        a.data.id === b.data.id &&
        a.data.title === b.data.title &&
        a.data.subtitle === b.data.subtitle &&
        a.data.selected === b.data.selected,
      empty: (a, b) => a.data.message === b.data.message,
    },
  })
}

export function ModelPickerSheet({ route }: ModelPickerSheetProps) {
  const { sessionId, currentModel = null } = route.params
  const insets = useSafeAreaInsets()
  const keyboardInset = useKeyboardInset()
  const { colors } = useTheme()
  const navigation = useNavigation<StackNavigationProp<ChatStackParamList>>()

  const [dataSource] = useState(createModelSource)
  const [defaultLabel, setDefaultLabel] = useState('Profile default')
  const [providerName, setProviderName] = useState('')
  const [models, setModels] = useState<ProviderModelInfo[]>([])
  const [filter, setFilter] = useState('')
  const [loading, setLoading] = useState(true)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const filterInputRef = useRef<NativeTextInput | null>(null)

  const showFilterDismiss = filter.length > 0 || keyboardInset > 0

  useEffect(() => {
    let active = true
    const load = async () => {
      try {
        const config = await zhermexApi.getConfig()
        if (!active) return
        const provider = config.profile.model.provider
        const defaultName = config.profile.model.name
        setProviderName(provider)
        setDefaultLabel(`${provider} · ${defaultName}`)

        const discovered = await zhermexApi.listProviderModels(provider)
        if (!active) return
        if (discovered.error) {
          setError(discovered.error)
        }
        setModels(discovered.models)
      } catch (err) {
        if (active) {
          setError(formatNetworkError(err))
        }
      } finally {
        if (active) {
          setLoading(false)
        }
      }
    }
    void load()
    return () => {
      active = false
    }
  }, [])

  useEffect(() => {
    const query = filter.trim().toLowerCase()
    const rows: ListItem<ModelRow>[] = []

    if (query.length === 0) {
      rows.push({
        type: 'option',
        key: 'default',
        data: {
          id: null,
          title: 'Profile default',
          subtitle: defaultLabel,
          selected: currentModel === null || currentModel === '',
        },
      })
    }

    const filtered = models.filter((m) => {
      if (query.length === 0) return true
      const haystack = `${m.id} ${m.name ?? ''} ${m.owned_by ?? ''}`.toLowerCase()
      return haystack.includes(query)
    })

    for (const model of filtered) {
      rows.push({
        type: 'option',
        key: model.id,
        data: {
          id: model.id,
          title: model.name || model.id,
          subtitle: model.name && model.name !== model.id ? model.id : providerName,
          selected: currentModel === model.id,
        },
      })
    }

    if (rows.length === 0) {
      rows.push({
        type: 'empty',
        key: 'empty',
        data: {
          message: loading ? 'Loading models…' : 'No matching models found.',
        },
      })
    }

    dataSource.replaceData(rows)
  }, [currentModel, dataSource, defaultLabel, filter, loading, models, providerName])

  const handleSelect = useCallback(
    async (modelId: string | null) => {
      if (saving) return
      void Keyboard.dismiss()
      setSaving(true)
      setError(null)
      try {
        if (sessionId) {
          await zhermexApi.updateSession(sessionId, { model_override: modelId })
        }
        chatBridge.emitModelPicked(modelId)
        navigation.goBack()
      } catch (err) {
        setError(formatNetworkError(err))
        setSaving(false)
      }
    },
    [navigation, saving, sessionId],
  )

  const clearFilterTap = useMemo(() => {
    const tap = new TapGestureRecognizer()
    tap.onTap = () => {
      setFilter('')
      filterInputRef.current?.setText('')
      void Keyboard.dismiss()
    }
    return [tap]
  }, [])

  const renderers = useMemo<ListRenderers<ModelRow>>(
    () => ({
      option: ({ item }) => (
        <ModelOptionRow option={item.data} onSelect={(id) => void handleSelect(id)} />
      ),
      empty: ({ item }) => (
        <View layout={{ padding: 32, alignItems: 'center' }}>
          <Text fontSize={14} color={colors.textMuted} textAlign="center" iosRenderer="label">
            {item.data.message}
          </Text>
        </View>
      ),
    }),
    [colors.textMuted, handleSelect],
  )

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <View layout={{ paddingTop: 20, paddingHorizontal: 16, paddingBottom: 10, gap: 10 }}>
        <Text fontSize={22} fontWeight="bold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
          Select model
        </Text>
        <View layout={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <TextInput
            ref={filterInputRef}
            placeholder="Filter models…"
            layout={{ flex: 1, height: 40, paddingHorizontal: 12, borderWidth: 1 }}
            style={{
              background: colors.surface,
              borderColor: colors.border,
              cornerRadius: 12,
            }}
            onTextChanged={(c) => setFilter(c.text)}
          />
          {showFilterDismiss ? (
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
              gestureRecognizers={clearFilterTap}
            >
              <Text fontSize={15} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
                ✕
              </Text>
            </View>
          ) : null}
        </View>
        {error ? (
          <Text fontSize={13} color={colors.error} iosRenderer="label">
            {error}
          </Text>
        ) : null}
      </View>

      <View layout={{ height: 1 }} style={{ background: colors.border }} />

      <List
        dataSource={dataSource}
        renderers={renderers}
        estimatedItemSize={64}
        contentPadding={{ top: 8, bottom: insets.bottom + keyboardInset + 24 }}
        layout={{ flex: 1 }}
      />
    </View>
  )
}
