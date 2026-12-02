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
import type {
  ChatStackParamList,
  CronsStackParamList,
  SettingsStackParamList,
} from './navigation/types'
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
import { ProfilesScreen } from './screens/ProfilesScreen'
import { SessionActionsSheet } from './screens/SessionActionsSheet'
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
        name="ModelPicker"
        component={ModelPickerSheet}
        options={{
          presentation: 'modal',
          headerShown: false,
          sheetAllowedDetents: [0.65, 0.92],
          sheetGrabberVisible: true,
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
      <Text fontSize={28} fontWeight="bold" color={colors.text}>
        Zhermex
      </Text>
      <Text fontSize={14} color={colors.textMuted} layout={{ marginTop: 8 }}>
        Connecting…
      </Text>
    </View>
  )
}

function RootRouter() {
  const { status } = useAuth()

  if (status === 'booting') {
    return <BootScreen />
  }

  if (status === 'unauthenticated') {
    return <LoginScreen />
  }

  return (
    <NavigationContainer>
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
