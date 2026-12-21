import Foundation

public enum AppearanceMode: String, Codable, Sendable, CaseIterable, Identifiable {
  case system
  case light
  case dark

  public var id: String { rawValue }
}

public final class SettingsStore: @unchecked Sendable {
  public static let shared = SettingsStore()

  private enum Keys {
    static let serverUrl = "zhermex.settings.serverUrl"
    static let profileSlug = "zhermex.settings.profileSlug"
    static let appearanceMode = "zhermex.settings.appearanceMode"
    static let sessionSeqs = "zhermex.sessionSeqs"
    static let apnsDeviceToken = "zhermex.apns.deviceToken"
    static let apnsPushEnabled = "zhermex.apns.pushEnabled"
    static let liveActivitiesEnabled = "zhermex.liveActivities.enabled"
  }

  private let lock = NSLock()
  private let defaults: UserDefaults
  private let syncKeychain: Bool

  public init(defaults: UserDefaults = .standard, syncKeychain: Bool = true) {
    self.defaults = defaults
    self.syncKeychain = syncKeychain
  }

  // MARK: - Server URL & Profile

  public var serverUrl: String {
    get { getServerUrl() }
    set { setServerUrl(newValue) }
  }

  public var profileSlug: String? {
    get { getProfileSlug() }
    set { setProfileSlug(newValue) }
  }

  public var appearanceMode: AppearanceMode {
    get { getAppearanceMode() }
    set { setAppearanceMode(newValue) }
  }

  public func getServerUrl() -> String {
    lock.lock()
    defer { lock.unlock() }
    guard let stored = defaults.string(forKey: Keys.serverUrl) else {
      return ServerURL.defaultURL
    }
    let trimmed = stored.trimmingCharacters(in: .whitespacesAndNewlines)
    return trimmed.isEmpty ? ServerURL.defaultURL : trimmed
  }

  public func setServerUrl(_ url: String) {
    var trimmed = url.trimmingCharacters(in: .whitespacesAndNewlines)
    while trimmed.hasSuffix("/") {
      trimmed.removeLast()
    }
    let resolved = trimmed.isEmpty ? ServerURL.defaultURL : trimmed

    lock.lock()
    defaults.set(resolved, forKey: Keys.serverUrl)
    lock.unlock()

    if syncKeychain {
      mirrorKeychainValue(account: KeychainStore.serverUrlAccount, value: resolved)
    }
  }

  public func getProfileSlug() -> String? {
    lock.lock()
    defer { lock.unlock() }
    guard
      let slug = defaults.string(forKey: Keys.profileSlug)?
        .trimmingCharacters(in: .whitespacesAndNewlines),
      !slug.isEmpty
    else {
      return nil
    }
    return slug
  }

  public func setProfileSlug(_ slug: String?) {
    let trimmed = slug?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    let resolved = trimmed.isEmpty ? nil : trimmed

    lock.lock()
    if let resolved {
      defaults.set(resolved, forKey: Keys.profileSlug)
    } else {
      defaults.removeObject(forKey: Keys.profileSlug)
    }
    lock.unlock()

    if syncKeychain {
      mirrorKeychainValue(account: KeychainStore.profileSlugAccount, value: resolved)
    }
  }

  public func syncNativeSettings() {
    guard syncKeychain else { return }
    mirrorKeychainValue(account: KeychainStore.serverUrlAccount, value: getServerUrl())
    mirrorKeychainValue(account: KeychainStore.profileSlugAccount, value: getProfileSlug())
  }

  // MARK: - Appearance

  public func getAppearanceMode() -> AppearanceMode {
    lock.lock()
    defer { lock.unlock() }
    guard let raw = defaults.string(forKey: Keys.appearanceMode),
      let mode = AppearanceMode(rawValue: raw)
    else {
      return .system
    }
    return mode
  }

  public func setAppearanceMode(_ mode: AppearanceMode) {
    lock.lock()
    defaults.set(mode.rawValue, forKey: Keys.appearanceMode)
    lock.unlock()
  }

  // MARK: - Session Sequence Watermarks

  public func getSessionLastSeq(_ sessionId: String) -> Int {
    lock.lock()
    defer { lock.unlock() }
    let map = defaults.dictionary(forKey: Keys.sessionSeqs) as? [String: Int]
    return map?[sessionId] ?? 0
  }

  public func setSessionLastSeq(_ sessionId: String, seq: Int) {
    lock.lock()
    defer { lock.unlock() }
    var map = (defaults.dictionary(forKey: Keys.sessionSeqs) as? [String: Int]) ?? [:]
    let current = map[sessionId] ?? 0
    if seq > current {
      map[sessionId] = seq
      defaults.set(map, forKey: Keys.sessionSeqs)
    }
  }

  public func clearSessionSeq(_ sessionId: String) {
    lock.lock()
    defer { lock.unlock() }
    guard var map = defaults.dictionary(forKey: Keys.sessionSeqs) as? [String: Int] else {
      return
    }
    map.removeValue(forKey: sessionId)
    defaults.set(map, forKey: Keys.sessionSeqs)
  }

  public func clearAllSessionSeqs() {
    lock.lock()
    defer { lock.unlock() }
    defaults.removeObject(forKey: Keys.sessionSeqs)
  }

  // MARK: - APNs Push Preferences

  public func getApnsDeviceToken() -> String? {
    lock.lock()
    defer { lock.unlock() }
    guard
      let token = defaults.string(forKey: Keys.apnsDeviceToken)?
        .trimmingCharacters(in: .whitespacesAndNewlines),
      !token.isEmpty
    else {
      return nil
    }
    return token
  }

  public func setApnsDeviceToken(_ token: String?) {
    let trimmed = token?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    lock.lock()
    if trimmed.isEmpty {
      defaults.removeObject(forKey: Keys.apnsDeviceToken)
    } else {
      defaults.set(trimmed, forKey: Keys.apnsDeviceToken)
    }
    lock.unlock()
  }

  public func isApnsPushEnabled() -> Bool {
    lock.lock()
    defer { lock.unlock() }
    if defaults.object(forKey: Keys.apnsPushEnabled) == nil {
      return true
    }
    return defaults.bool(forKey: Keys.apnsPushEnabled)
  }

  public func setApnsPushEnabled(_ enabled: Bool) {
    lock.lock()
    defaults.set(enabled, forKey: Keys.apnsPushEnabled)
    lock.unlock()
  }

  public func isLiveActivitiesEnabled() -> Bool {
    lock.lock()
    defer { lock.unlock() }
    if defaults.object(forKey: Keys.liveActivitiesEnabled) == nil {
      return true
    }
    return defaults.bool(forKey: Keys.liveActivitiesEnabled)
  }

  public func setLiveActivitiesEnabled(_ enabled: Bool) {
    lock.lock()
    defaults.set(enabled, forKey: Keys.liveActivitiesEnabled)
    lock.unlock()
  }

  // MARK: - Auth Token (Keychain)

  public func getToken() -> String? {
    do {
      guard
        let value = try KeychainStore.getString(
          service: KeychainStore.service,
          account: KeychainStore.tokenAccount
        ), !value.isEmpty
      else {
        return nil
      }
      return value
    } catch {
      return nil
    }
  }

  public func setToken(_ token: String) {
    do {
      try KeychainStore.setString(
        service: KeychainStore.service,
        account: KeychainStore.tokenAccount,
        value: token
      )
    } catch {
      // Keychain write failed; caller handles missing token on next auth check.
    }
  }

  public func clearToken() {
    do {
      _ = try KeychainStore.remove(
        service: KeychainStore.service,
        account: KeychainStore.tokenAccount
      )
    } catch {
      // Best-effort token removal.
    }
  }

  // MARK: - Helpers

  private func mirrorKeychainValue(account: String, value: String?) {
    do {
      if let value, !value.isEmpty {
        try KeychainStore.setString(
          service: KeychainStore.service,
          account: account,
          value: value
        )
      } else {
        _ = try KeychainStore.remove(
          service: KeychainStore.service,
          account: account
        )
      }
    } catch {
      // Best-effort native settings sync for App Intents / extensions.
    }
  }
}
