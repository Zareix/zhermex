import Foundation

nonisolated enum ZhermexDeepLinkDispatcher {
  static let openUrlNotification = Notification.Name("com.raphaelgc.zhermex.openURL")
  static let pendingUrlDefaultsKey = "zhermex.pending_deep_link"

  static func dispatch(url: URL) {
    dispatch(urlString: url.absoluteString)
  }

  static func dispatch(urlString: String) {
    let trimmed = urlString.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else { return }

    UserDefaults.standard.set(trimmed, forKey: pendingUrlDefaultsKey)
    if Thread.isMainThread {
      NotificationCenter.default.post(name: openUrlNotification, object: trimmed)
    } else {
      DispatchQueue.main.async {
        NotificationCenter.default.post(name: openUrlNotification, object: trimmed)
      }
    }
  }

  static func buildNewChatURL(
    prompt: String? = nil,
    autoSend: Bool = false,
    profileSlug: String? = nil,
    model: String? = nil
  ) -> URL? {
    var components = URLComponents()
    components.scheme = "zhermex"
    components.host = "new"

    var items: [URLQueryItem] = []
    if let prompt = prompt?.trimmingCharacters(in: .whitespacesAndNewlines), !prompt.isEmpty {
      items.append(URLQueryItem(name: "prompt", value: prompt))
    }
    if autoSend {
      items.append(URLQueryItem(name: "auto_send", value: "1"))
    }
    if let profileSlug = profileSlug?.trimmingCharacters(in: .whitespacesAndNewlines),
      !profileSlug.isEmpty
    {
      items.append(URLQueryItem(name: "profile", value: profileSlug))
    }
    if let model = model?.trimmingCharacters(in: .whitespacesAndNewlines), !model.isEmpty {
      items.append(URLQueryItem(name: "model", value: model))
    }
    if !items.isEmpty {
      components.queryItems = items
    }
    return components.url
  }

  static func buildSessionURL(
    sessionId: String,
    title: String? = nil,
    profileSlug: String? = nil
  ) -> URL? {
    let trimmedId = sessionId.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmedId.isEmpty else { return nil }

    var components = URLComponents()
    components.scheme = "zhermex"
    components.host = "session"
    components.path = "/\(trimmedId)"

    var items: [URLQueryItem] = []
    if let title = title?.trimmingCharacters(in: .whitespacesAndNewlines), !title.isEmpty {
      items.append(URLQueryItem(name: "title", value: title))
    }
    if let profileSlug = profileSlug?.trimmingCharacters(in: .whitespacesAndNewlines),
      !profileSlug.isEmpty
    {
      items.append(URLQueryItem(name: "profile", value: profileSlug))
    }
    if !items.isEmpty {
      components.queryItems = items
    }
    return components.url
  }
}
