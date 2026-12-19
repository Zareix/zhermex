@preconcurrency import ActivityKit
import Foundation
import Observation
import UIKit
import UserNotifications
import ZhermexCore

@Observable
final class PushNotificationManager {
  static let shared = PushNotificationManager()

  private(set) var authorizationStatus: UNAuthorizationStatus = .notDetermined
  private(set) var deviceToken: String?
  private(set) var pushToStartToken: String?
  private(set) var registeredDevice: ApnsDeviceRecord?
  private(set) var registeredDevices: [ApnsDeviceRecord] = []
  private(set) var isEnabled: Bool
  private(set) var isSyncing = false
  private(set) var lastError: String?

  private var isAuthenticated = false
  private var pushToStartTask: Task<Void, Never>?
  private let api: ZhermexAPIClient
  private let settings: SettingsStore

  init(api: ZhermexAPIClient = .shared, settings: SettingsStore = .shared) {
    self.api = api
    self.settings = settings
    self.deviceToken = settings.getApnsDeviceToken()
    self.isEnabled = settings.isApnsPushEnabled()
  }

  static var currentApnsEnvironment: ApnsEnvironment {
    #if DEBUG
      return .sandbox
    #else
      return .production
    #endif
  }

  static var isSimulator: Bool {
    #if targetEnvironment(simulator)
      return true
    #else
      return false
    #endif
  }

  func refreshStatus() async {
    let notifSettings = await UNUserNotificationCenter.current().notificationSettings()
    authorizationStatus = notifSettings.authorizationStatus
  }

  func syncAuthenticationState(isAuthenticated: Bool) async {
    self.isAuthenticated = isAuthenticated
    await refreshStatus()
    guard isAuthenticated else {
      registeredDevice = nil
      registeredDevices = []
      return
    }
    await refreshRegisteredDevices()
    if isEnabled && isAuthorized {
      UIApplication.shared.registerForRemoteNotifications()
      observePushToStartTokensIfNeeded()
      if let token = deviceToken {
        await uploadToken(token)
      }
    }
  }

  private func observePushToStartTokensIfNeeded() {
    guard pushToStartTask == nil else { return }
    pushToStartTask = Task { [weak self] in
      for await tokenData in Activity<RunActivityAttributes>.pushToStartTokenUpdates {
        if Task.isCancelled { break }
        guard let self else { break }
        let hex = ApnsHelpers.hexToken(from: tokenData)
        self.pushToStartToken = hex
        if self.isEnabled && self.isAuthenticated, let token = self.deviceToken {
          await self.uploadToken(token)
        }
      }
    }
  }

  func requestAuthorizationAndRegister() async {
    lastError = nil
    do {
      let granted = try await UNUserNotificationCenter.current().requestAuthorization(
        options: [.alert, .badge, .sound]
      )
      await refreshStatus()
      if granted {
        isEnabled = true
        settings.setApnsPushEnabled(true)
        UIApplication.shared.registerForRemoteNotifications()
        if let token = deviceToken, isAuthenticated {
          await uploadToken(token)
        }
      }
    } catch {
      lastError = error.localizedDescription
    }
  }

  func setEnabled(_ enabled: Bool) async {
    lastError = nil
    isEnabled = enabled
    settings.setApnsPushEnabled(enabled)

    if enabled {
      await refreshStatus()
      if authorizationStatus == .notDetermined {
        await requestAuthorizationAndRegister()
      } else if isAuthorized {
        UIApplication.shared.registerForRemoteNotifications()
        if let token = deviceToken, isAuthenticated {
          await uploadToken(token)
        }
      }
    } else if let token = deviceToken, isAuthenticated {
      await unregisterToken(token)
    }
  }

  func handleDeviceToken(_ tokenData: Data) {
    let hex = ApnsHelpers.hexToken(from: tokenData)
    deviceToken = hex
    settings.setApnsDeviceToken(hex)
    lastError = nil

    guard isAuthenticated, isEnabled else { return }
    Task {
      await uploadToken(hex)
    }
  }

  func handleRegistrationError(_ error: Error) {
    if Self.isSimulator {
      return
    }
    lastError = error.localizedDescription
  }

  func refreshRegisteredDevices() async {
    guard isAuthenticated else { return }
    do {
      let devices = try await api.listApnsDevices()
      registeredDevices = devices
      if let token = deviceToken {
        registeredDevice = devices.first { $0.deviceToken == token }
      }
    } catch {
      // Best-effort refresh; keep existing state if offline.
    }
  }

  func unregisterBeforeLogout() async {
    guard let token = deviceToken ?? settings.getApnsDeviceToken() else { return }
    do {
      try await api.unregisterApnsDevice(token: token)
    } catch {
      // Best-effort cleanup before auth token is cleared.
    }
    registeredDevice = nil
    registeredDevices = []
    isAuthenticated = false
  }

  var isAuthorized: Bool {
    authorizationStatus == .authorized
      || authorizationStatus == .provisional
      || authorizationStatus == .ephemeral
  }

  private func uploadToken(_ token: String) async {
    isSyncing = true
    defer { isSyncing = false }
    do {
      let label = UIDevice.current.name
      let record = try await api.registerApnsDevice(
        deviceToken: token,
        environment: Self.currentApnsEnvironment,
        pushToStartToken: pushToStartToken,
        label: label.isEmpty ? "iPhone" : label
      )
      registeredDevice = record
      lastError = nil
      await refreshRegisteredDevices()
    } catch {
      lastError = formatNetworkError(error)
    }
  }

  private func unregisterToken(_ token: String) async {
    isSyncing = true
    defer { isSyncing = false }
    do {
      try await api.unregisterApnsDevice(token: token)
      registeredDevice = nil
      lastError = nil
      await refreshRegisteredDevices()
    } catch let error as APIClientError where error.status == 404 {
      registeredDevice = nil
      lastError = nil
      await refreshRegisteredDevices()
    } catch {
      lastError = formatNetworkError(error)
    }
  }
}
