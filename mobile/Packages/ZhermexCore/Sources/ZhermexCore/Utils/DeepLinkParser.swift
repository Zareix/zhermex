import Foundation

public enum DeepLinkAction: Sendable, Equatable, Hashable {
  case newChat(
    prompt: String?,
    autoSend: Bool,
    modelOverride: String?,
    profileSlug: String?
  )
  case openSession(
    sessionId: String,
    title: String?,
    profileSlug: String?
  )
}

public enum DeepLinkParser: Sendable {
  /// Parses `zhermex://` deep links used by iOS App Intents and Bark notifications:
  /// - `zhermex://new?prompt=...&auto_send=1&model=...&profile=...`
  /// - `zhermex://chat` (alias for `new`)
  /// - `zhermex://session/<id>?title=...&profile=...`
  /// - `zhermex://chat/<id>?title=...&profile=...`
  public static func parse(_ rawUrl: String) -> DeepLinkAction? {
    let trimmed = rawUrl.trimmingCharacters(in: .whitespacesAndNewlines)
    guard trimmed.lowercased().hasPrefix("zhermex://") else {
      return nil
    }

    let withoutScheme = String(trimmed.dropFirst("zhermex://".count))
    let withoutHash: String
    if let hashIndex = withoutScheme.firstIndex(of: "#") {
      withoutHash = String(withoutScheme[..<hashIndex])
    } else {
      withoutHash = withoutScheme
    }

    let pathPart: String
    let queryPart: String
    if let queryIndex = withoutHash.firstIndex(of: "?") {
      pathPart = String(withoutHash[..<queryIndex])
      queryPart = String(withoutHash[withoutHash.index(after: queryIndex)...])
    } else {
      pathPart = withoutHash
      queryPart = ""
    }

    let segments =
      pathPart
      .split(separator: "/", omittingEmptySubsequences: false)
      .map { safeDecode(String($0)).trimmingCharacters(in: .whitespacesAndNewlines) }
      .filter { !$0.isEmpty }

    let params = parseQuery(queryPart)
    let profileSlug = nonEmpty(params["profile"])
    let route = segments.first?.lowercased() ?? "new"

    if route == "session" || (route == "chat" && segments.count >= 2) {
      let secondSegment = segments.count >= 2 ? segments[1] : nil
      guard let sessionId = nonEmpty(secondSegment ?? params["id"] ?? params["session_id"]) else {
        return nil
      }
      return .openSession(
        sessionId: sessionId,
        title: nonEmpty(params["title"]),
        profileSlug: profileSlug
      )
    }

    if route == "new" || route == "chat" {
      if let sessionIdParam = nonEmpty(params["session_id"]) {
        return .openSession(
          sessionId: sessionIdParam,
          title: nonEmpty(params["title"]),
          profileSlug: profileSlug
        )
      }
      return .newChat(
        prompt: nonEmpty(params["prompt"] ?? params["message"] ?? params["text"]),
        autoSend: isTruthyFlag(params["auto_send"] ?? params["send"]),
        modelOverride: nonEmpty(params["model"]),
        profileSlug: profileSlug
      )
    }

    return nil
  }

  public static func parse(_ url: URL) -> DeepLinkAction? {
    parse(url.absoluteString)
  }

  private static func safeDecode(_ value: String) -> String {
    let withSpaces = value.replacingOccurrences(of: "+", with: " ")
    return withSpaces.removingPercentEncoding ?? value
  }

  private static func parseQuery(_ queryString: String) -> [String: String] {
    var params: [String: String] = [:]
    guard !queryString.isEmpty else { return params }
    for part in queryString.split(separator: "&", omittingEmptySubsequences: false) {
      if part.isEmpty { continue }
      let rawKey: String
      let rawValue: String
      if let eqIndex = part.firstIndex(of: "=") {
        rawKey = String(part[..<eqIndex])
        rawValue = String(part[part.index(after: eqIndex)...])
      } else {
        rawKey = String(part)
        rawValue = ""
      }
      let key = safeDecode(rawKey).trimmingCharacters(in: .whitespacesAndNewlines)
      if key.isEmpty { continue }
      params[key] = safeDecode(rawValue)
    }
    return params
  }

  private static func isTruthyFlag(_ value: String?) -> Bool {
    guard let value else { return false }
    let normalized = value.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    return normalized == "1" || normalized == "true" || normalized == "yes"
  }

  private static func nonEmpty(_ value: String?) -> String? {
    guard let trimmed = value?.trimmingCharacters(in: .whitespacesAndNewlines),
      !trimmed.isEmpty
    else {
      return nil
    }
    return trimmed
  }
}

public func parseZhermexDeepLink(_ rawUrl: String) -> DeepLinkAction? {
  DeepLinkParser.parse(rawUrl)
}

public func parseZhermexDeepLink(_ url: URL) -> DeepLinkAction? {
  DeepLinkParser.parse(url)
}
