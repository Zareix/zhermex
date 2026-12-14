import Foundation
import Testing
import ZhermexCore

@Suite("HtmlPreview")
struct HtmlPreviewTests {

  @Test("Detects HTML attachments by MIME type or file extension")
  func detectsHtmlAttachments() {
    #expect(isHtmlAttachment(mimeType: "text/html", filename: "report"))
    #expect(isHtmlAttachment(mimeType: "text/html; charset=utf-8", filename: "chart.txt"))
    #expect(isHtmlAttachment(mimeType: "application/xhtml+xml", filename: "doc"))
    #expect(isHtmlAttachment(mimeType: "application/octet-stream", filename: "dashboard.HTML"))
    #expect(isHtmlAttachment(mimeType: "text/plain", filename: "index.htm"))
    #expect(!isHtmlAttachment(mimeType: "image/png", filename: "chart.png"))
    #expect(!isHtmlAttachment(mimeType: "text/plain", filename: "notes.md"))
  }

  @Test("Injects strict offline CSP into full documents and fragments")
  func injectsStrictOfflineCsp() {
    let full = "<!DOCTYPE html><html><head><title>Chart</title></head><body><p>Hi</p></body></html>"
    let preparedFull = prepareSandboxedHtmlDocument(full, includeResizeBridge: true)
    #expect(preparedFull.contains("Content-Security-Policy"))
    #expect(preparedFull.contains("default-src 'none'"))
    #expect(preparedFull.contains("connect-src 'none'"))
    #expect(preparedFull.contains("zhermexHtml"))
    #expect(preparedFull.contains("<title>Chart</title>"))

    let fragment = "<div class=\"card\">Hello</div>"
    let preparedFragment = prepareSandboxedHtmlDocument(fragment, includeResizeBridge: false)
    #expect(preparedFragment.hasPrefix("<!DOCTYPE html>"))
    #expect(preparedFragment.contains("Content-Security-Policy"))
    #expect(preparedFragment.contains(fragment))
    #expect(!preparedFragment.contains("zhermexHtml"))
  }
}
