import { useNavigation } from 'nitro-ui-navigation'
import { ScrollView, ScrollViewContent, Text, View, useSafeAreaInsets } from 'nitro-ui-renderer'
import { chatBridge } from '../lib/chatBridge'
import { GlassButton } from '../components/GlassButton'
import { useTheme } from '../theme'

/**
 * Long-press menu on the send button of a running chat: steer the active run
 * now, or queue the message for after the run (issue #16 + #17).
 */
export function SendChoiceSheet() {
  const insets = useSafeAreaInsets()
  const { colors } = useTheme()
  const navigation = useNavigation()

  const choose = (choice: 'steer' | 'queue') => {
    chatBridge.emitSendChoice(choice)
    navigation.goBack()
  }

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      <ScrollView layout={{ flex: 1 }} contentInsetAdjustmentBehavior="never">
        <ScrollViewContent
          layout={{
            paddingTop: 22,
            paddingHorizontal: 20,
            paddingBottom: insets.bottom + 24,
          }}
        >
          <Text fontSize={22} fontWeight="bold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
            Send while running
          </Text>

          <View layout={{ marginTop: 18, gap: 10 }}>
            <GlassButton
              label="Steer now"
              variant="primary"
              fullWidth
              onPress={() => choose('steer')}
            />
            <GlassButton
              label="Queue after run"
              fullWidth
              onPress={() => choose('queue')}
            />
          </View>

          <Text
            fontSize={13}
            lineHeight={18}
            color={colors.textMuted}
            iosRenderer="label"
            layout={{ marginTop: 14 }}
          >
            Steering interrupts the current response and continues the same run with your message.
            Queued messages are sent automatically when the run finishes.
          </Text>
        </ScrollViewContent>
      </ScrollView>
    </View>
  )
}
