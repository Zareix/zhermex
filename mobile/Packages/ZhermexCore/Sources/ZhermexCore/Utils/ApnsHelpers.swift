import Foundation

public enum ApnsHelpers: Sendable {
  /// Encodes raw APNs device token bytes from UIKit as a lowercase hex string.
  public static func hexToken(from data: Data) -> String {
    data.map { String(format: "%02x", $0) }.joined()
  }

  /// Extracts a valid `zhermex://` deep link URL from an APNs notification `userInfo` dictionary.
  public static func extractDeepLinkURL(from userInfo: [AnyHashable: Any]) -> String? {
    if let raw = userInfo["url"] as? String {
      let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
      if DeepLinkParser.parse(trimmed) != nil {
        return trimmed
      }
    }
    if let sessionId = (userInfo["session_id"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
      !sessionId.isEmpty
    {
      let encoded = sessionId.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? sessionId
      if let profile = (userInfo["profile"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
        !profile.isEmpty
      {
        let encodedProfile = profile.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? profile
        return "zhermex://session/\(encoded)?profile=\(encodedProfile)"
      }
      return "zhermex://session/\(encoded)"
    }
    return nil
  }
}
