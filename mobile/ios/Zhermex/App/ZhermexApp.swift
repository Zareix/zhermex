import SwiftUI
import ZhermexCore

@main
struct ZhermexApp: App {
  @UIApplicationDelegateAdaptor(ZhermexAppDelegate.self) private var appDelegate
  @Environment(\.scenePhase) private var scenePhase
  @State private var auth = AuthStore()
  @State private var router = AppRouter()
  private let pushManager = PushNotificationManager.shared
  private let liveActivities = LiveActivityManager.shared

  var body: some Scene {
    WindowGroup {
      RootView()
        .environment(auth)
        .environment(router)
        .environment(pushManager)
        .environment(liveActivities)
        .preferredColorScheme(auth.appearanceMode.preferredColorScheme)
        .task {
          await auth.retryBoot()
          await pushManager.syncAuthenticationState(isAuthenticated: auth.status == .authenticated)
          await router.consumePendingDeepLinkIfNeeded(auth: auth)
        }
        .onOpenURL { url in
          Task {
            await router.handleIncomingURL(url.absoluteString, auth: auth)
          }
        }
        .onReceive(NotificationCenter.default.publisher(for: ZhermexDeepLinkDispatcher.openUrlNotification)) {
          notification in
          if let rawUrl = notification.object as? String {
            UserDefaults.standard.removeObject(forKey: ZhermexDeepLinkDispatcher.pendingUrlDefaultsKey)
            Task {
              await router.handleIncomingURL(rawUrl, auth: auth)
            }
          }
        }
        .onChange(of: auth.status) { _, newStatus in
          if newStatus == .unauthenticated {
            router.selectedTab = .chats
            router.chatPath = []
            router.cronsPath = []
            router.settingsPath = []
          }
          Task {
            await pushManager.syncAuthenticationState(isAuthenticated: newStatus == .authenticated)
            if newStatus == .authenticated {
              await router.consumePendingDeepLinkIfNeeded(auth: auth)
            }
          }
        }
        .onChange(of: scenePhase) { _, newPhase in
          if newPhase == .active {
            Task {
              await pushManager.syncAuthenticationState(
                isAuthenticated: auth.status == .authenticated
              )
              if auth.status == .authenticated {
                await liveActivities.reconcileOrphans()
              }
            }
          }
        }
        .task(id: "\(auth.status == .authenticated)|\(auth.serverUrl)|\(auth.profileVersion)") {
          guard auth.status == .authenticated else { return }
          await liveActivities.reconcileOrphans()
          let stream = ActivityStreamClient.stream(
            baseUrl: auth.serverUrl,
            token: SettingsStore.shared.getToken(),
            profileSlug: auth.activeProfile?.slug
          )
          for await event in stream {
            guard !Task.isCancelled else { break }
            await liveActivities.handleActivitySnapshot(
              sessionId: event.sessionId,
              isRunning: event.isRunning
            )
          }
        }
        .onChange(of: auth.profileVersion) { oldVal, newVal in
          if oldVal != 0 && oldVal != newVal {
            router.resetPathsForProfileSwitch()
          }
        }
    }
  }
}

private struct RootView: View {
  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  var body: some View {
    switch auth.status {
    case .booting:
      BootView()
    case .unauthenticated:
      LoginView()
    case .authenticated:
      MainTabView()
    }
  }
}

private struct BootView: View {
  @Environment(\.colorScheme) private var colorScheme

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    ZStack {
      palette.background.ignoresSafeArea()
      VStack(spacing: 12) {
        Image(systemName: "brain.head.profile")
          .font(.system(size: 40, weight: .semibold))
          .foregroundStyle(palette.text)
        Text("Zhermex")
          .font(.title.bold())
          .foregroundStyle(palette.text)
        ProgressView()
          .tint(palette.textMuted)
        Text("Connecting…")
          .font(.subheadline)
          .foregroundStyle(palette.textMuted)
      }
    }
  }
}

private struct MainTabView: View {
  @Environment(AppRouter.self) private var router
  @Environment(AuthStore.self) private var auth

  var body: some View {
    @Bindable var bindableRouter = router
    TabView(selection: $bindableRouter.selectedTab) {
      Tab("Chats", systemImage: "bubble.left.and.bubble.right", value: AppTab.chats) {
        NavigationStack(path: $bindableRouter.chatPath) {
          SessionsView()
            .navigationDestination(for: ChatRoute.self) { route in
              ChatView(route: route)
            }
        }
      }

      Tab("Crons", systemImage: "clock", value: AppTab.crons) {
        NavigationStack(path: $bindableRouter.cronsPath) {
          CronsListView()
            .navigationDestination(for: CronDetailRoute.self) { route in
              CronDetailView(cronId: route.cronId)
            }
        }
      }

      if auth.codeAvailable {
        Tab("Code", systemImage: "chevron.left.forwardslash.chevron.right", value: AppTab.code) {
          NavigationStack {
            CodeIssuesView()
          }
        }
      }

      Tab("Settings", systemImage: "gearshape", value: AppTab.settings) {
        NavigationStack(path: $bindableRouter.settingsPath) {
          SettingsView()
            .navigationDestination(for: SettingsRoute.self) { route in
              switch route {
              case .systemHealth:
                SystemHealthView()
              case .notifiers:
                NotificationsView()
              case .integrations:
                IntegrationsSettingsView()
              case .profiles:
                ProfilesView()
              case .tokens:
                TokensView()
              case .agentWeb(let profileSlug):
                ProfileAgentWebView(profileSlug: profileSlug)
              case .memory(let profileSlug):
                MemoryView(profileSlug: profileSlug)
              case .skillsList(let profileSlug):
                SkillsListView(profileSlug: profileSlug)
              case .skillEditor(let slug, let profileSlug):
                SkillEditorView(slug: slug, profileSlug: profileSlug)
              case .mcp(let profileSlug):
                McpView(profileSlug: profileSlug)
              case .codeSettings(let profileSlug):
                CodeSettingsView(profileSlug: profileSlug)
              case .profileUsage(let profileSlug):
                ObservabilityView(profileSlug: profileSlug)
              case .configYaml(let scope, let profileSlug):
                ConfigYamlView(scope: scope, profileSlug: profileSlug)
              }
            }
        }
      }
    }
    .tabBarMinimizeBehavior(.onScrollDown)
    .onAppear {
      if !auth.codeAvailable, router.selectedTab == .code {
        router.selectedTab = .chats
      } else if router.selectedTab == .code, !auth.codeEnabled {
        Task { await auth.switchToCompatibleCodeProfileIfNeeded() }
      }
    }
    .onChange(of: auth.codeAvailable) { _, isAvailable in
      // The tab leaves the hierarchy when no profile has Code enabled; never keep selecting a missing tab.
      if !isAvailable, router.selectedTab == .code {
        router.selectedTab = .chats
      }
    }
    .onChange(of: router.selectedTab) { _, newTab in
      if newTab == .code, !auth.codeEnabled {
        Task { await auth.switchToCompatibleCodeProfileIfNeeded() }
      }
    }
  }
}
