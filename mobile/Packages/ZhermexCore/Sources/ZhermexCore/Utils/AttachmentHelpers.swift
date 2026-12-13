import Foundation

private let posixLocale = Locale(identifier: "en_US_POSIX")

public enum AttachmentDefaults: Sendable {
  public static let maxFileBytes = 10 * 1024 * 1024
  public static let maxFilesPerMessage = 10
  public static let maxMessageTotalBytes = 25 * 1024 * 1024
  public static let maxInlineTextBytes = 32 * 1024
  public static let maxInlineTotalBytes = 64 * 1024
}

private let safeInlineImageMimes: Set<String> = [
  "image/png",
  "image/jpeg",
  "image/webp",
  "image/gif",
]

/// Same allow-list as the server's `is_safe_inline_image` (`attachments.rs`).
public func isSafeInlineImageMime(_ mime: String) -> Bool {
  safeInlineImageMimes.contains(mime.lowercased())
}

public func formatBytes(_ bytes: Int) -> String {
  if bytes < 1024 {
    return "\(bytes) B"
  }
  let kb = Double(bytes) / 1024.0
  if kb < 1024 {
    if kb < 10 {
      let rounded = (kb * 10).rounded() / 10
      return rounded.truncatingRemainder(dividingBy: 1) == 0
        ? "\(Int(rounded)) KB"
        : String(format: "%.1f KB", locale: posixLocale, rounded)
    }
    return "\(Int(kb.rounded())) KB"
  }
  let mb = kb / 1024.0
  if mb < 10 {
    let rounded = (mb * 10).rounded() / 10
    return rounded.truncatingRemainder(dividingBy: 1) == 0
      ? "\(Int(rounded)) MB"
      : String(format: "%.1f MB", locale: posixLocale, rounded)
  }
  return "\(Int(mb.rounded())) MB"
}

/// Attachment metadata shown in committed user message rows.
public struct MessageAttachmentInfo: Sendable, Equatable, Hashable, Identifiable {
  public let id: String?
  public let localPath: String?
  public let filename: String
  public let mimeType: String
  public let sizeBytes: Int
  public let isImage: Bool

  public init(
    id: String? = nil,
    localPath: String? = nil,
    filename: String,
    mimeType: String,
    sizeBytes: Int,
    isImage: Bool
  ) {
    self.id = id
    self.localPath = localPath
    self.filename = filename
    self.mimeType = mimeType
    self.sizeBytes = sizeBytes
    self.isImage = isImage
  }
}

public func attachmentsFromParts(_ parts: [ContentPart]) -> [MessageAttachmentInfo] {
  var result: [MessageAttachmentInfo] = []
  for part in parts {
    switch part {
    case .attachment(let id, let filename, let mimeType, let sizeBytes):
      result.append(
        MessageAttachmentInfo(
          id: id,
          localPath: nil,
          filename: filename,
          mimeType: mimeType,
          sizeBytes: sizeBytes,
          isImage: isSafeInlineImageMime(mimeType)
        )
      )
    case .imageUrl:
      result.append(
        MessageAttachmentInfo(
          id: nil,
          localPath: nil,
          filename: "image",
          mimeType: "image/*",
          sizeBytes: 0,
          isImage: true
        )
      )
    default:
      break
    }
  }
  return result
}
