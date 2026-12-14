import Foundation

private let posixLocale = Locale(identifier: "en_US_POSIX")

public enum AttachmentDefaults: Sendable {
  public static let maxFileBytes = 10 * 1024 * 1024
  public static let maxFilesPerMessage = 10
  public static let maxMessageTotalBytes = 25 * 1024 * 1024
  public static let maxInlineTextBytes = 32 * 1024
  public static let maxInlineTotalBytes = 64 * 1024
  public static let maxHtmlPreviewBytes = 2 * 1024 * 1024
}

public let strictHtmlPreviewCsp: String = [
  "default-src 'none'",
  "script-src 'unsafe-inline'",
  "style-src 'unsafe-inline'",
  "img-src data: blob:",
  "font-src data:",
  "media-src data: blob:",
  "connect-src 'none'",
  "form-action 'none'",
  "frame-src 'none'",
  "object-src 'none'",
  "base-uri 'none'"
].joined(separator: "; ")

/// Returns `true` when an attachment is an HTML document eligible for sandboxed preview.
public func isHtmlAttachment(mimeType: String, filename: String) -> Bool {
  let firstPart = mimeType.split(separator: ";").first ?? ""
  let baseMime = firstPart.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
  if baseMime == "text/html" || baseMime == "application/xhtml+xml" {
    return true
  }
  let lower = filename.lowercased()
  return lower.hasSuffix(".html") || lower.hasSuffix(".htm")
}

/// Wraps or augments an HTML document with a strict offline CSP meta tag and an optional
/// `WKScriptMessageHandler` (`zhermexHtml`) resize bridge for sandboxed `WKWebView` preview.
public func prepareSandboxedHtmlDocument(
  _ rawHtml: String,
  includeResizeBridge: Bool = true
) -> String {
  let cspMeta = "<meta http-equiv=\"Content-Security-Policy\" content=\"\(strictHtmlPreviewCsp)\">"
  var doc = rawHtml

  if let headRange = doc.range(of: "<head\\b[^>]*>", options: [.regularExpression, .caseInsensitive]) {
    doc.insert(contentsOf: "\n\(cspMeta)\n", at: headRange.upperBound)
  } else if let htmlRange = doc.range(
    of: "<html\\b[^>]*>",
    options: [.regularExpression, .caseInsensitive]
  ) {
    doc.insert(
      contentsOf: "\n<head><meta charset=\"utf-8\">\(cspMeta)</head>\n",
      at: htmlRange.upperBound
    )
  } else {
    let viewport = "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">"
    doc = """
      <!DOCTYPE html>
      <html><head><meta charset="utf-8">\(viewport)\(cspMeta)</head><body>
      \(doc)
      </body></html>
      """
  }

  if includeResizeBridge {
    let bridge = """
      <script>(function(){
      var last=0;var raf=0;
      function measure(){
        raf=0;
        var d=document.documentElement;var b=document.body;
        var h=Math.ceil(Math.max(b?b.scrollHeight:0,b?b.offsetHeight:0,d?d.scrollHeight:0));
        if(h>0&&Math.abs(h-last)>1){
          last=h;
          try{window.webkit.messageHandlers.zhermexHtml.postMessage({height:h});}catch(_){}
        }
      }
      function schedule(){if(!raf){raf=requestAnimationFrame(measure);}}
      window.addEventListener("load",schedule);
      if(typeof ResizeObserver!=="undefined"){
        new ResizeObserver(schedule).observe(document.documentElement);
        if(document.body){new ResizeObserver(schedule).observe(document.body);}
      }
      if(typeof MutationObserver!=="undefined"){
        new MutationObserver(schedule).observe(
          document.documentElement,
          {childList:true,subtree:true,attributes:true}
        );
      }
      schedule();
      })();</script>
      """
    if let bodyClose = doc.range(of: "</body>", options: .caseInsensitive) {
      doc.insert(contentsOf: "\n\(bridge)\n", at: bodyClose.lowerBound)
    } else {
      doc.append("\n\(bridge)")
    }
  }

  return doc
}

private let safeInlineImageMimes: Set<String> = [
  "image/png",
  "image/jpeg",
  "image/webp",
  "image/gif"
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

  public var isHtml: Bool {
    isHtmlAttachment(mimeType: mimeType, filename: filename)
  }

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
