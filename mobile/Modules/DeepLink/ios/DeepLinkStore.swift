internal import Foundation
internal import NitroModules

final class DeepLinkStore {
  static let shared = DeepLinkStore()

  static let openUrlNotification = Notification.Name("com.raphaelgc.zhermex.openURL")
  static let pendingUrlDefaultsKey = "zhermex.pending_deep_link"

  private var listeners: [UUID: (String) -> Void] = [:]
  private var observer: (any NSObjectProtocol)?

  private init() {
    observer = NotificationCenter.default.addObserver(
      forName: Self.openUrlNotification,
      object: nil,
      queue: .main
    ) { [weak self] notification in
      guard let url = notification.object as? String, !url.isEmpty else {
        return
      }
      self?.handleIncomingUrl(url)
    }
  }

  func consumePendingUrl() -> String? {
    let url = UserDefaults.standard.string(forKey: Self.pendingUrlDefaultsKey)
    if url != nil {
      UserDefaults.standard.removeObject(forKey: Self.pendingUrlDefaultsKey)
    }
    guard let trimmed = url?.trimmingCharacters(in: .whitespacesAndNewlines), !trimmed.isEmpty else {
      return nil
    }
    return trimmed
  }

  func addListener(_ listener: any Callback<String, Void>) -> DeepLinkSubscription {
    let id = UUID()
    listeners[id] = { url in
      try? listener.callSync(url)
    }
    return DeepLinkSubscription(
      remove: .native { [weak self] in
        self?.listeners.removeValue(forKey: id)
      }
    )
  }

  private func handleIncomingUrl(_ url: String) {
    let currentListeners = Array(listeners.values)
    guard !currentListeners.isEmpty else {
      UserDefaults.standard.set(url, forKey: Self.pendingUrlDefaultsKey)
      return
    }
    UserDefaults.standard.removeObject(forKey: Self.pendingUrlDefaultsKey)
    for listener in currentListeners {
      listener(url)
    }
  }
}
