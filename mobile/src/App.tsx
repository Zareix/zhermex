import { useCallback, useEffect, useRef, useState, type ComponentRef } from 'react'
import { DeepLink } from 'app-deeplink'
import { Platform } from 'nitro-ui-core'
import {
  createBottomTabNavigator,
  createStackNavigator,
  NavigationContainer,
} from 'nitro-ui-navigation'
import { Text, View } from 'nitro-ui-renderer'
import exploreIcon from './assets/icons/explore.svg'
import homeIcon from './assets/icons/home.svg'
import { AuthProvider, useAuth } from './context/AuthContext'
import { parseZhermexDeepLink } from './lib/deepLinks'
import type {
  ChatStackParamList,
  CronsStackParamList,
  SettingsStackParamList,
} from './navigation/types'
import { AttachmentPickerSheet } from './screens/AttachmentPickerSheet'
import { AttachmentPreviewSheet } from './screens/AttachmentPreviewSheet'
import { ChatScreen } from './screens/ChatScreen'
import { ConfigYamlScreen } from './screens/ConfigYamlScreen'
import { CronDetailScreen } from './screens/CronDetailScreen'
import { CronEditorSheet } from './screens/CronEditorSheet'
import { CronsListScreen } from './screens/CronsListScreen'
import { LoginScreen } from './screens/LoginScreen'
import { McpScreen } from './screens/McpScreen'
import { MemoryScreen } from './screens/MemoryScreen'
import { ModelPickerSheet } from './screens/ModelPickerSheet'
import { NotificationsScreen } from './screens/NotificationsScreen'
import { ObservabilityScreen } from './screens/ObservabilityScreen'
import { ProfilesScreen } from './screens/ProfilesScreen'
import { ProfileSwitcherSheet } from './screens/ProfileSwitcherSheet'
import { SessionActionsSheet } from './screens/SessionActionsSheet'
import { SendChoiceSheet } from './screens/SendChoiceSheet'
import { SessionsScreen } from './screens/SessionsScreen'
import { SettingsScreen } from './screens/SettingsScreen'
import { SkillEditorScreen } from './screens/SkillEditorScreen'
import { SkillsListScreen } from './screens/SkillsListScreen'
import { TokensScreen } from './screens/TokensScreen'
import { useTheme } from './theme'

const Tab = createBottomTabNavigator()
const ChatStack = createStackNavigator<ChatStackParamList>()
const CronsStack = createStackNavigator<CronsStackParamList>()
const SettingsStack = createStackNavigator<SettingsStackParamList>()

function ChatTabNavigator() {
  return (
    <ChatStack.Navigator initialRouteName="Sessions">
      <ChatStack.Screen
        name="Sessions"
        component={SessionsScreen}
        options={{ headerShown: false, title: 'Chats' }}
      />
      <ChatStack.Screen
        name="Chat"
        component={ChatScreen}
        options={{ title: 'Chat' }}
      />
      <ChatStack.Screen
        name="SessionActions"
        component={SessionActionsSheet}
        options={{
          presentation: 'modal',
          headerShown: false,
          sheetAllowedDetents: [0.55, 0.85],
          sheetGrabberVisible: true,
        }}
      />
      <ChatStack.Screen
        name="SendChoice"
        component={SendChoiceSheet}
        options={{
          presentation: 'modal',
          headerShown: false,
          sheetAllowedDetents: [0.35, 0.6],
          sheetGrabberVisible: true,
        }}
      />
      <ChatStack.Screen
        name="ModelPicker"
        component={ModelPickerSheet}
        options={{
          presentation: 'modal',
          headerShown: false,
          sheetAllowedDetents: [0.65, 0.92],
          sheetGrabberVisible: true,
        }}
      />
      <ChatStack.Screen
        name="ProfileSwitcher"
        component={ProfileSwitcherSheet}
        options={{
          presentation: 'modal',
          headerShown: false,
          sheetAllowedDetents: [0.45, 0.8],
          sheetGrabberVisible: true,
        }}
      />
      <ChatStack.Screen
        name="AttachmentPicker"
        component={AttachmentPickerSheet}
        options={{
          presentation: 'modal',
          headerShown: false,
          sheetAllowedDetents: [0.4, 0.65],
          sheetGrabberVisible: true,
        }}
      />
      <ChatStack.Screen
        name="AttachmentPreview"
        component={AttachmentPreviewSheet}
        options={{
          presentation: 'modal',
          headerShown: false,
        }}
      />
    </ChatStack.Navigator>
  )
}

function CronsTabNavigator() {
  return (
    <CronsStack.Navigator initialRouteName="CronsList">
      <CronsStack.Screen
        name="CronsList"
        component={CronsListScreen}
        options={{ headerShown: false, title: 'Crons' }}
      />
      <CronsStack.Screen
        name="CronDetail"
        component={CronDetailScreen}
        options={{ title: 'Cron' }}
      />
      <CronsStack.Screen
        name="CronEditor"
        component={CronEditorSheet}
        options={{
          presentation: 'modal',
          headerShown: false,
          sheetAllowedDetents: [0.85, 0.95],
          sheetGrabberVisible: true,
        }}
      />
    </CronsStack.Navigator>
  )
}

function SettingsTabNavigator() {
  return (
    <SettingsStack.Navigator initialRouteName="SettingsHome">
      <SettingsStack.Screen
        name="SettingsHome"
        component={SettingsScreen}
        options={{ headerShown: false, title: 'Settings' }}
      />
      <SettingsStack.Screen
        name="Memory"
        component={MemoryScreen}
        options={{ title: 'Memory & Soul' }}
      />
      <SettingsStack.Screen
        name="SkillsList"
        component={SkillsListScreen}
        options={{ title: 'Skills' }}
      />
      <SettingsStack.Screen
        name="SkillEditor"
        component={SkillEditorScreen}
        options={{ title: 'Skill' }}
      />
      <SettingsStack.Screen
        name="Mcp"
        component={McpScreen}
        options={{ title: 'MCP Servers' }}
      />
      <SettingsStack.Screen
        name="Observability"
        component={ObservabilityScreen}
        options={{ title: 'Usage & Health' }}
      />
      <SettingsStack.Screen
        name="Notifications"
        component={NotificationsScreen}
        options={{ title: 'Notifications & Web' }}
      />
      <SettingsStack.Screen
        name="ConfigYaml"
        component={ConfigYamlScreen}
        options={{ title: 'Config (YAML)' }}
      />
      <SettingsStack.Screen
        name="Profiles"
        component={ProfilesScreen}
        options={{ title: 'Profiles' }}
      />
      <SettingsStack.Screen
        name="Tokens"
        component={TokensScreen}
        options={{ title: 'API Tokens' }}
      />
    </SettingsStack.Navigator>
  )
}

function BootScreen() {
  const { colors } = useTheme()
  return (
    <View
      layout={{ flex: 1, justifyContent: 'center', alignItems: 'center' }}
      style={{ background: colors.background }}
    >
      <Text fontSize={28} fontWeight="bold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
        Zhermex
      </Text>
      <Text fontSize={14} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text" layout={{ marginTop: 8 }}>
        Connecting…
      </Text>
    </View>
  )
}

function RootRouter() {
  const { status, activeProfile, switchProfile } = useAuth()
  const navRef = useRef<ComponentRef<typeof NavigationContainer> | null>(null)
  const [navReady, setNavReady] = useState(false)
  const pendingUrlRef = useRef<string | null>(null)

  const handleDeepLinkUrl = useCallback(
    async (rawUrl: string) => {
      const action = parseZhermexDeepLink(rawUrl)
      if (!action) return

      const nav = navRef.current
      if (!nav || !nav.isReady()) {
        pendingUrlRef.current = rawUrl
        return
      }

      if (action.profileSlug && action.profileSlug !== activeProfile?.slug) {
        await switchProfile(action.profileSlug)
      }

      const nonce = `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`
      const chatParams: ChatStackParamList['Chat'] =
        action.type === 'open_session'
          ? {
              sessionId: action.sessionId,
              title: action.title,
              nonce,
            }
          : {
              title: 'New chat',
              initialPrompt: action.prompt,
              autoSend: action.autoSend,
              modelOverride: action.modelOverride,
              nonce,
            }

      nav.dispatch({
        type: 'NAVIGATE',
        payload: {
          name: 'ChatsTab',
          params: {
            screen: 'Chat',
            initial: false,
            params: chatParams,
          },
        },
      })
    },
    [activeProfile?.slug, switchProfile],
  )

  useEffect(() => {
    if (status !== 'authenticated') {
      setNavReady(false)
      return
    }
    const subscription = DeepLink.addOnUrlListener((url) => {
      void handleDeepLinkUrl(url)
    })
    return () => {
      subscription.remove()
    }
  }, [handleDeepLinkUrl, status])

  useEffect(() => {
    if (status !== 'authenticated' || !navReady) return
    const queued = pendingUrlRef.current ?? DeepLink.consumePendingUrl()
    pendingUrlRef.current = null
    if (!queued) return

    const frameId = requestAnimationFrame(() => {
      void handleDeepLinkUrl(queued)
    })
    return () => {
      cancelAnimationFrame(frameId)
    }
  }, [handleDeepLinkUrl, navReady, status])

  if (status === 'booting') {
    return <BootScreen />
  }

  if (status === 'unauthenticated') {
    return <LoginScreen />
  }

  return (
    <NavigationContainer ref={navRef} onReady={() => setNavReady(true)}>
      <Tab.Navigator>
        <Tab.Screen
          name="ChatsTab"
          component={ChatTabNavigator}
          options={{
            title: 'Chats',
            tabBarIcon: Platform.select({
              ios: { sfSymbol: 'bubble.left.and.bubble.right' },
              android: homeIcon,
            }),
          }}
        />
        <Tab.Screen
          name="CronsTab"
          component={CronsTabNavigator}
          options={{
            title: 'Crons',
            tabBarIcon: Platform.select({
              ios: { sfSymbol: 'clock' },
              android: exploreIcon,
            }),
          }}
        />
        <Tab.Screen
          name="SettingsTab"
          component={SettingsTabNavigator}
          options={{
            title: 'Settings',
            tabBarIcon: Platform.select({
              ios: { sfSymbol: 'gearshape' },
              android: exploreIcon,
            }),
          }}
        />
      </Tab.Navigator>
    </NavigationContainer>
  )
}

export function App() {
  return (
    <AuthProvider>
      <RootRouter />
    </AuthProvider>
  )
}
