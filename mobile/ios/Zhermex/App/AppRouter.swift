import Foundation
import Observation
import ZhermexCore

enum AppTab: Hashable, Sendable {
  case chats
  case crons
  /// Only present in the tab bar while `AuthStore.codeAvailable` is true.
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
  // Global scope (`config.yaml` & account)
  case systemHealth
  case notifiers
  case integrations
  case profiles
  case tokens

  // Profile scope (`profile.yaml` & workspace; `nil` targets the active profile)
  case agentWeb(profileSlug: String?)
  case memory(profileSlug: String?)
  case skillsList(profileSlug: String?)
  case skillEditor(slug: String?, profileSlug: String?)
  case mcp(profileSlug: String?)
  case codeSettings(profileSlug: String?)
  case profileUsage(profileSlug: String?)

  // Scope-bound YAML editor
  case configYaml(scope: ConfigScope, profileSlug: String?)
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

  /// Chat route to restore after a profile-switch navigation reset (cross-profile session open).
  private var pendingChatRouteAfterProfileSwitch: ChatRoute?

  func openSession(id: String, title: String) {
    applyChatRoute(ChatRoute(sessionId: id, title: title))
  }

  func openSessionInProfile(
    id: String,
    title: String,
    profileSlug: String?,
    auth: AuthStore
  ) async {
    await openChatRoute(
      ChatRoute(sessionId: id, title: title),
      profileSlug: profileSlug,
      auth: auth
    )
  }

  func openNewChat(
    prompt: String? = nil,
    autoSend: Bool = false,
    modelOverride: String? = nil
  ) {
    applyChatRoute(
      ChatRoute(
        sessionId: nil,
        title: "New chat",
        initialPrompt: prompt,
        autoSend: autoSend,
        modelOverride: modelOverride
      )
    )
  }

  func openNewChat(profileSlug: String, auth: AuthStore) async {
    await openChatRoute(
      ChatRoute(sessionId: nil, title: "New chat"),
      profileSlug: profileSlug,
      auth: auth
    )
  }

  private func openChatRoute(
    _ route: ChatRoute,
    profileSlug: String?,
    auth: AuthStore
  ) async {
    guard let profileSlug, !profileSlug.isEmpty,
      profileSlug != auth.activeProfile?.slug,
      auth.profiles.contains(where: { $0.slug == profileSlug })
    else {
      applyChatRoute(route)
      return
    }
    pendingChatRouteAfterProfileSwitch = route
    await auth.switchProfile(slug: profileSlug)
  }

  private func applyChatRoute(_ route: ChatRoute) {
    selectedTab = .chats
    chatPath = [route]
  }

  func resetPathsForProfileSwitch() {
    let pendingRoute = pendingChatRouteAfterProfileSwitch
    pendingChatRouteAfterProfileSwitch = nil
    chatPath = []
    cronsPath = []
    settingsPath = []
    sessionsRefreshToken += 1
    cronsRefreshToken += 1
    if let pendingRoute {
      applyChatRoute(pendingRoute)
    }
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
      await openSessionInProfile(
        id: sessionId,
        title: title ?? "Chat",
        profileSlug: profileSlug,
        auth: auth
      )

    case .newChat(let prompt, let autoSend, let modelOverride, let profileSlug):
      if let profileSlug, profileSlug != auth.activeProfile?.slug,
        auth.profiles.contains(where: { $0.slug == profileSlug })
      {
        pendingChatRouteAfterProfileSwitch = ChatRoute(
          sessionId: nil,
          title: "New chat",
          initialPrompt: prompt,
          autoSend: autoSend,
          modelOverride: modelOverride
        )
        await auth.switchProfile(slug: profileSlug)
      } else {
        openNewChat(prompt: prompt, autoSend: autoSend, modelOverride: modelOverride)
      }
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
