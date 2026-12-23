import Foundation
import Observation
import ZhermexCore

enum AuthStatus: Sendable, Equatable {
  case booting
  case unauthenticated
  case authenticated
}

@Observable
final class AuthStore {
  private(set) var status: AuthStatus = .booting
  private(set) var serverUrl: String
  private(set) var user: UserRecord?
  private(set) var profiles: [ProfileRecord] = []
  private(set) var activeProfile: ProfileRecord?
  private(set) var profileVersion: Int = 0
  private(set) var bootError: String?
  /// Active profile's `code_enabled` flag (used for profile-scoped features like `CronKind.code`).
  private(set) var codeEnabled = false
  /// Slugs of profiles with Code enabled (global integrations + non-empty `code.repos`).
  private(set) var codeEnabledSlugs: Set<String> = []
  /// Last Code-compatible profile used on this device, preferred when auto-switching into the Code tab.
  private var lastCodeProfileSlug: String?

  /// Drives the conditional `Code` tab: visible while at least one profile is compatible
  /// (falls back to `codeEnabled` on older servers omitting `code_enabled_by_profile`).
  var codeAvailable: Bool { !codeEnabledSlugs.isEmpty || codeEnabled }

  private var codeEnabledTask: Task<Void, Never>?

  var appearanceMode: AppearanceMode {
    didSet {
      settings.appearanceMode = appearanceMode
    }
  }

  private let api: ZhermexAPIClient
  private let settings: SettingsStore

  init(api: ZhermexAPIClient = .shared, settings: SettingsStore = .shared) {
    self.api = api
    self.settings = settings
    self.serverUrl = settings.getServerUrl()
    self.appearanceMode = settings.appearanceMode

    api.setUnauthorizedHandler { [weak self] in
      Task { @MainActor [weak self] in
        self?.handleUnauthorized()
      }
    }
  }

  func retryBoot() async {
    settings.syncNativeSettings()
    let savedUrl = settings.getServerUrl()
    let savedToken = settings.getToken()
    serverUrl = savedUrl

    guard let savedToken, !savedToken.isEmpty else {
      bootError = nil
      status = .unauthenticated
      return
    }

    status = .booting
    bootError = nil
    do {
      try await hydrateSession(url: savedUrl, token: savedToken)
    } catch let error as APIClientError where error.status == 401 || error.status == 403 {
      codeEnabledTask?.cancel()
      codeEnabledTask = nil
      settings.clearToken()
      settings.clearAllSessionSeqs()
      user = nil
      profiles = []
      activeProfile = nil
      codeEnabled = false
      codeEnabledSlugs = []
      lastCodeProfileSlug = nil
      status = .unauthenticated
    } catch {
      bootError = formatNetworkError(error)
      status = .unauthenticated
    }
  }

  func loginWithPassword(serverUrl rawUrl: String, username: String, password: String) async throws {
    let normalized = normalizeServerUrl(rawUrl)
    let res = try await api.login(
      username: username.trimmingCharacters(in: .whitespacesAndNewlines),
      password: password,
      label: "Zhermex iOS",
      serverUrl: normalized
    )
    settings.setServerUrl(normalized)
    settings.setToken(res.token)
    settings.setProfileSlug(res.activeProfile.slug)
    let profileList = try await api.listProfiles(serverUrl: normalized, token: res.token)
    serverUrl = normalized
    user = res.user
    profiles = profileList
    activeProfile = res.activeProfile
    bootError = nil
    profileVersion += 1
    status = .authenticated
    scheduleCodeEnabledRefresh()
  }

  func loginWithToken(serverUrl rawUrl: String, token rawToken: String) async throws {
    let normalized = normalizeServerUrl(rawUrl)
    let token = rawToken.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !token.isEmpty else {
      throw APIClientError(status: 0, message: "Please paste a personal API token.")
    }
    settings.setServerUrl(normalized)
    try await hydrateSession(url: normalized, token: token)
    settings.setToken(token)
    profileVersion += 1
  }

  /// Switches instantly; the Code availability map refreshes in the background so deep links and
  /// profile pickers never wait on the network.
  func switchProfile(slug: String) async {
    guard let next = profiles.first(where: { $0.slug == slug }) else { return }
    settings.setProfileSlug(next.slug)
    activeProfile = next
    if !codeEnabledSlugs.isEmpty {
      codeEnabled = codeEnabledSlugs.contains(next.slug)
    }
    if codeEnabled {
      lastCodeProfileSlug = next.slug
    }
    profileVersion += 1
    scheduleCodeEnabledRefresh()
  }

  /// Returns the preferred Code-compatible profile slug (last used Code profile if still compatible,
  /// otherwise the first compatible profile in `profiles` order).
  func compatibleCodeProfileSlug() -> String? {
    if let last = lastCodeProfileSlug, codeEnabledSlugs.contains(last) {
      return last
    }
    if let firstProfile = profiles.first(where: { codeEnabledSlugs.contains($0.slug) }) {
      return firstProfile.slug
    }
    return codeEnabledSlugs.sorted().first
  }

  /// Switches to a Code-compatible profile when the active profile is not compatible.
  /// Returns `true` if a profile switch occurred.
  @discardableResult
  func switchToCompatibleCodeProfileIfNeeded() async -> Bool {
    guard !codeEnabled, let target = compatibleCodeProfileSlug(), target != activeProfile?.slug else {
      return false
    }
    await switchProfile(slug: target)
    return true
  }

  /// Re-reads `code_enabled` and `code_enabled_by_profile`. Best-effort: on failure the previous value
  /// stays, so callers never fail (or log out) because of this flag. Await it when the result
  /// matters (after saving Code settings); elsewhere fire and forget.
  func refreshCodeEnabled() async {
    codeEnabledTask?.cancel()
    codeEnabledTask = nil
    await performRefreshCodeEnabled()
  }

  private func scheduleCodeEnabledRefresh() {
    codeEnabledTask?.cancel()
    codeEnabledTask = Task { [weak self] in
      await self?.performRefreshCodeEnabled()
    }
  }

  private func performRefreshCodeEnabled() async {
    let targetSlug = activeProfile?.slug
    guard let response = try? await api.authStatus(), response.authenticated else { return }
    guard !Task.isCancelled, status == .authenticated, activeProfile?.slug == targetSlug else { return }
    applyCodeAvailability(
      codeEnabled: response.codeEnabled,
      byProfile: response.codeEnabledByProfile,
      activeSlug: targetSlug
    )
  }

  private func applyCodeAvailability(
    codeEnabled rawEnabled: Bool?,
    byProfile: [String: Bool]?,
    activeSlug: String?
  ) {
    if let byProfile {
      let enabledSlugs = Set(byProfile.compactMap { $0.value ? $0.key : nil })
      codeEnabledSlugs = enabledSlugs
      if let activeSlug, let entry = byProfile[activeSlug] {
        codeEnabled = entry
      } else {
        codeEnabled = rawEnabled ?? false
      }
    } else {
      let enabled = rawEnabled ?? false
      codeEnabled = enabled
      if enabled, let activeSlug {
        codeEnabledSlugs = [activeSlug]
      } else {
        codeEnabledSlugs = []
      }
    }
    if codeEnabled, let activeSlug {
      lastCodeProfileSlug = activeSlug
    }
  }

  func refreshProfiles() async throws {
    let profileList = try await api.listProfiles()
    profiles = profileList
    let currentSlug = settings.getProfileSlug()
    let matched =
      (currentSlug.flatMap { slug in profileList.first(where: { $0.slug == slug }) })
      ?? profileList.first
    if let matched {
      let switched = matched.slug != activeProfile?.slug
      if switched {
        settings.setProfileSlug(matched.slug)
      }
      activeProfile = matched
      if switched {
        scheduleCodeEnabledRefresh()
      }
    }
  }

  func logout() async {
    codeEnabledTask?.cancel()
    codeEnabledTask = nil
    codeEnabled = false
    codeEnabledSlugs = []
    lastCodeProfileSlug = nil
    await LiveActivityManager.shared.endAll()
    await PushNotificationManager.shared.unregisterBeforeLogout()
    do {
      try await api.logout()
    } catch {
      // Ignore network/already-revoked errors on logout
    }
    settings.clearToken()
    settings.clearAllSessionSeqs()
    user = nil
    profiles = []
    activeProfile = nil
    codeEnabled = false
    codeEnabledSlugs = []
    lastCodeProfileSlug = nil
    bootError = nil
    status = .unauthenticated
  }

  private func hydrateSession(url: String, token: String) async throws {
    let normalized = normalizeServerUrl(url)
    async let meTask = api.me(serverUrl: normalized, token: token)
    async let profilesTask = api.listProfiles(serverUrl: normalized, token: token)
    let (me, profileList) = try await (meTask, profilesTask)

    let savedSlug = settings.getProfileSlug()
    let matched =
      savedSlug.flatMap { slug in profileList.first(where: { $0.slug == slug }) }
      ?? me.activeProfile

    settings.setProfileSlug(matched.slug)
    settings.setServerUrl(normalized)

    serverUrl = normalized
    user = me.user
    profiles = profileList
    activeProfile = matched
    // Servers predating Code orchestration omit the flags.
    applyCodeAvailability(
      codeEnabled: me.codeEnabled,
      byProfile: me.codeEnabledByProfile,
      activeSlug: matched.slug
    )
    bootError = nil
    status = .authenticated
  }

  private func handleUnauthorized() {
    codeEnabledTask?.cancel()
    codeEnabledTask = nil
    settings.clearToken()
    settings.clearAllSessionSeqs()
    user = nil
    profiles = []
    activeProfile = nil
    codeEnabled = false
    codeEnabledSlugs = []
    lastCodeProfileSlug = nil
    bootError = "Your session expired. Please sign in again."
    status = .unauthenticated
  }
}
