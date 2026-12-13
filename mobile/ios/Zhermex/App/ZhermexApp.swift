import SwiftUI
import ZhermexCore

@main
struct ZhermexApp: App {
  @State private var auth = AuthStore()
  @State private var router = AppRouter()

  var body: some Scene {
    WindowGroup {
      RootView()
        .environment(auth)
        .environment(router)
        .preferredColorScheme(auth.appearanceMode.preferredColorScheme)
        .task {
          await auth.retryBoot()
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
          if newStatus == .authenticated {
            Task {
              await router.consumePendingDeepLinkIfNeeded(auth: auth)
            }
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

      Tab("Settings", systemImage: "gearshape", value: AppTab.settings) {
        NavigationStack(path: $bindableRouter.settingsPath) {
          SettingsView()
            .navigationDestination(for: SettingsRoute.self) { route in
              switch route {
              case .memory:
                MemoryView()
              case .skillsList:
                SkillsListView()
              case .skillEditor(let slug):
                SkillEditorView(slug: slug)
              case .mcp:
                McpView()
              case .observability:
                ObservabilityView()
              case .notifications:
                NotificationsView()
              case .configYaml:
                ConfigYamlView()
              case .profiles:
                ProfilesView()
              case .tokens:
                TokensView()
              }
            }
        }
      }
    }
    .tabBarMinimizeBehavior(.onScrollDown)
  }
}
