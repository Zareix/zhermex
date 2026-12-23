import Foundation
import Observation
import ZhermexCore

enum AppTab: Hashable, Sendable {
  case chats
  case crons
  /// Only present in the tab bar while `AuthStore.codeEnabled` is true.
  case code
  case settings
}

struct ChatRoute: Hashable, Sendable {
  let sessionId: String?
  let title: String
  let initialPrompt: String?
  let autoSend: Bool
  let modelOverride: String?
  let nonce: String

  init(
    sessionId: String? = nil,
    title: String = "New chat",
    initialPrompt: String? = nil,
    autoSend: Bool = false,
    modelOverride: String? = nil,
    nonce: String = UUID().uuidString
  ) {
    self.sessionId = sessionId
    self.title = title
    self.initialPrompt = initialPrompt
    self.autoSend = autoSend
    self.modelOverride = modelOverride
    self.nonce = nonce
  }
}

struct CronDetailRoute: Hashable, Sendable {
  let cronId: String
}

enum SettingsRoute: Hashable, Sendable {
  case memory
  case skillsList
  case skillEditor(slug: String?)
  case mcp
  case observability
  case notifications
  case configYaml
  case profiles
  case tokens
  case codeSettings
}

@Observable
final class AppRouter {
  var selectedTab: AppTab = .chats
  var chatPath: [ChatRoute] = []
  var cronsPath: [CronDetailRoute] = []
  var settingsPath: [SettingsRoute] = []

  /// Incremented when sessions list should refresh (e.g. session created/updated/deleted in chat).
  var sessionsRefreshToken: Int = 0

  /// Incremented when crons list should refresh (e.g. cron created/updated/deleted).
  var cronsRefreshToken: Int = 0

  /// Queued deep link URL received while unauthenticated or booting.
  private var pendingUrl: String?

  func openSession(id: String, title: String) {
    selectedTab = .chats
    chatPath = [ChatRoute(sessionId: id, title: title)]
  }

  func openNewChat(
    prompt: String? = nil,
    autoSend: Bool = false,
    modelOverride: String? = nil
  ) {
    selectedTab = .chats
    chatPath = [
      ChatRoute(
        sessionId: nil,
        title: "New chat",
        initialPrompt: prompt,
        autoSend: autoSend,
        modelOverride: modelOverride
      )
    ]
  }

  func resetPathsForProfileSwitch() {
    chatPath = []
    cronsPath = []
    settingsPath = []
    sessionsRefreshToken += 1
    cronsRefreshToken += 1
  }

  func notifySessionsChanged() {
    sessionsRefreshToken += 1
  }

  func notifyCronsChanged() {
    cronsRefreshToken += 1
  }

  func handleIncomingURL(_ rawUrl: String, auth: AuthStore) async {
    let trimmed = rawUrl.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else { return }

    guard auth.status == .authenticated else {
      pendingUrl = trimmed
      return
    }

    guard let action = parseZhermexDeepLink(trimmed) else { return }

    switch action {
    case .openSession(let sessionId, let title, let profileSlug):
      if let profileSlug, profileSlug != auth.activeProfile?.slug {
        await auth.switchProfile(slug: profileSlug)
      }
      openSession(id: sessionId, title: title ?? "Chat")

    case .newChat(let prompt, let autoSend, let modelOverride, let profileSlug):
      if let profileSlug, profileSlug != auth.activeProfile?.slug {
        await auth.switchProfile(slug: profileSlug)
      }
      openNewChat(prompt: prompt, autoSend: autoSend, modelOverride: modelOverride)
    }
  }

  func consumePendingDeepLinkIfNeeded(auth: AuthStore) async {
    guard auth.status == .authenticated else { return }
    let fromDefaults = UserDefaults.standard.string(forKey: ZhermexDeepLinkDispatcher.pendingUrlDefaultsKey)
    if fromDefaults != nil {
      UserDefaults.standard.removeObject(forKey: ZhermexDeepLinkDispatcher.pendingUrlDefaultsKey)
    }
    let next = pendingUrl ?? fromDefaults
    pendingUrl = nil
    if let next {
      await handleIncomingURL(next, auth: auth)
    }
  }
}
