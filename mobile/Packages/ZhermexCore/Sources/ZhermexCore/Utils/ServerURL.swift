import Foundation

public enum ServerURL: Sendable {
  public static let defaultURL = "http://localhost:8787"

  private static let loopbackRegex =
    #"^http://(?:localhost|127\.0\.0\.1|\[::1\])(?::\d+)?(?:[/?#]|$)"#

  public static func normalize(_ raw: String) -> String {
    var trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    while trimmed.hasSuffix("/") {
      trimmed.removeLast()
    }
    if trimmed.isEmpty {
      return defaultURL
    }
    let lower = trimmed.lowercased()
    if lower.hasPrefix("http://") || lower.hasPrefix("https://") {
      return trimmed
    }
    return "http://\(trimmed)"
  }

  /// True when the server is plain HTTP outside loopback, so bearer tokens travel unencrypted.
  public static func isInsecure(_ raw: String) -> Bool {
    let url = normalize(raw)
    guard url.lowercased().hasPrefix("http://") else {
      return false
    }
    return url.range(of: loopbackRegex, options: [.regularExpression, .caseInsensitive]) == nil
  }
}

public func normalizeServerUrl(_ raw: String) -> String {
  ServerURL.normalize(raw)
}

public func isInsecureServerUrl(_ raw: String) -> Bool {
  ServerURL.isInsecure(raw)
}
