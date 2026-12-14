import Foundation
import SwiftUI
import UIKit
import WebKit
import ZhermexCore

private final class HtmlAttachmentCache: @unchecked Sendable {
  static let shared = HtmlAttachmentCache()

  private let cache: NSCache<NSString, NSString> = {
    let store = NSCache<NSString, NSString>()
    store.countLimit = 32
    store.totalCostLimit = 16 * 1024 * 1024
    return store
  }()

  func html(for key: String) -> String? {
    cache.object(forKey: key as NSString) as String?
  }

  func setHtml(_ value: String, for key: String) {
    cache.setObject(value as NSString, forKey: key as NSString, cost: value.utf8.count)
  }
}

struct HtmlAttachmentView: View {
  let attachment: MessageAttachmentInfo
  let palette: ZhermexPalette

  @State private var rawHtml: String?
  @State private var errorMessage: String?
  @State private var showSource = false
  @State private var showFullscreen = false
  @State private var copied = false
  @State private var measuredHeight: CGFloat = 220

  private var titleLabel: String {
    if attachment.sizeBytes > 0 {
      return "\(attachment.filename) · \(formatBytes(attachment.sizeBytes))"
    }
    return attachment.filename
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      headerBar

      Divider()
        .overlay(palette.border)

      if let errorMessage {
        HStack(alignment: .top, spacing: 6) {
          Image(systemName: "exclamationmark.triangle.fill")
            .font(.caption)
            .foregroundStyle(palette.error)
            .padding(.top, 1)
          Text(errorMessage)
            .font(.caption)
            .foregroundStyle(palette.error)
            .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .background(palette.error.opacity(0.08))
      } else if let rawHtml {
        if showSource {
          sourceCodeView(rawHtml)
        } else {
          SandboxedHtmlWebView(
            html: prepareSandboxedHtmlDocument(rawHtml, includeResizeBridge: true),
            interactive: false,
            measuredHeight: $measuredHeight
          )
          .frame(maxWidth: .infinity)
          .frame(height: min(max(measuredHeight, 96), 460))
          .background(Color.white)
        }
      } else {
        HStack(spacing: 8) {
          ProgressView()
            .controlSize(.small)
          Text("Loading HTML preview…")
            .font(.caption)
            .foregroundStyle(palette.textMuted)
        }
        .frame(maxWidth: .infinity, minHeight: 88)
        .background(palette.surface)
      }
    }
    .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
    .overlay(
      RoundedRectangle(cornerRadius: 10, style: .continuous)
        .strokeBorder(palette.border, lineWidth: 1)
    )
    .task(id: attachment.id) {
      await loadHtml()
    }
    .sheet(isPresented: $showFullscreen) {
      if let rawHtml {
        HtmlFullscreenSheet(
          filename: attachment.filename,
          rawHtml: rawHtml
        )
      }
    }
  }

  private var headerBar: some View {
    HStack(spacing: 10) {
      HStack(spacing: 5) {
        Image(systemName: "doc.richtext")
          .font(.caption)
          .foregroundStyle(palette.textMuted)
        Text(titleLabel)
          .font(.caption.monospaced().weight(.medium))
          .foregroundStyle(palette.textMuted)
          .lineLimit(1)
      }

      Spacer()

      if rawHtml != nil {
        Button {
          showSource.toggle()
        } label: {
          Image(systemName: showSource ? "eye" : "chevron.left.forwardslash.chevron.right")
            .font(.caption.weight(.medium))
            .foregroundStyle(palette.textMuted)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(showSource ? "Show HTML preview" : "Show HTML source")

        Button {
          showFullscreen = true
        } label: {
          Image(systemName: "arrow.up.left.and.arrow.down.right")
            .font(.caption.weight(.medium))
            .foregroundStyle(palette.textMuted)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Expand HTML preview")
      }

      if let rawHtml {
        Button {
          UIPasteboard.general.string = rawHtml
          copied = true
          Task {
            try? await Task.sleep(for: .seconds(1.5))
            copied = false
          }
        } label: {
          HStack(spacing: 4) {
            Image(systemName: copied ? "checkmark" : "doc.on.doc")
            Text(copied ? "Copied" : "Copy")
          }
          .font(.caption2.weight(.medium))
          .foregroundStyle(copied ? palette.success : palette.textMuted)
        }
        .buttonStyle(.plain)
      }
    }
    .padding(.horizontal, 12)
    .padding(.vertical, 8)
    .background(palette.codeHeaderBg)
  }

  private func sourceCodeView(_ code: String) -> some View {
    ScrollView(.horizontal, showsIndicators: true) {
      Text(highlightedHtml(code))
        .font(.system(.footnote, design: .monospaced))
        .lineSpacing(3)
        .textSelection(.enabled)
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
    .background(palette.codeBg)
  }

  private func highlightedHtml(_ code: String) -> AttributedString {
    let tokens = SyntaxHighlighter.highlight(code, language: "html")
    var out = AttributedString()
    for token in tokens {
      var piece = AttributedString(token.text)
      piece.foregroundColor = palette.syntax.color(for: token.kind)
      out.append(piece)
    }
    return out
  }

  private func loadHtml() async {
    errorMessage = nil
    guard let id = attachment.id else {
      errorMessage = "Missing attachment ID."
      return
    }
    if attachment.sizeBytes > AttachmentDefaults.maxHtmlPreviewBytes {
      errorMessage = "HTML file is too large to preview (\(formatBytes(attachment.sizeBytes)))."
      return
    }
    if let cached = HtmlAttachmentCache.shared.html(for: id) {
      rawHtml = cached
      return
    }
    do {
      let data = try await ZhermexAPIClient.shared.fetchAttachmentData(id: id)
      guard data.count <= AttachmentDefaults.maxHtmlPreviewBytes else {
        errorMessage = "HTML file exceeds 2 MB preview limit."
        return
      }
      guard let decoded = String(data: data, encoding: .utf8) else {
        errorMessage = "HTML file is not valid UTF-8."
        return
      }
      HtmlAttachmentCache.shared.setHtml(decoded, for: id)
      rawHtml = decoded
    } catch {
      errorMessage = error.localizedDescription
    }
  }
}

private struct HtmlFullscreenSheet: View {
  let filename: String
  let rawHtml: String

  @Environment(\.dismiss) private var dismiss
  @State private var copied = false
  @State private var dummyHeight: CGFloat = 0

  var body: some View {
    NavigationStack {
      SandboxedHtmlWebView(
        html: prepareSandboxedHtmlDocument(rawHtml, includeResizeBridge: false),
        interactive: true,
        measuredHeight: $dummyHeight
      )
      .background(Color.white)
      .navigationTitle(filename)
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .topBarLeading) {
          Button {
            UIPasteboard.general.string = rawHtml
            copied = true
            Task {
              try? await Task.sleep(for: .seconds(1.5))
              copied = false
            }
          } label: {
            Label(copied ? "Copied" : "Copy", systemImage: copied ? "checkmark" : "doc.on.doc")
          }
        }
        ToolbarItem(placement: .topBarTrailing) {
          Button("Done") {
            dismiss()
          }
        }
      }
    }
  }
}

private struct SandboxedHtmlWebView: UIViewRepresentable {
  let html: String
  let interactive: Bool
  @Binding var measuredHeight: CGFloat

  static let messageHandlerName = "zhermexHtml"

  func makeCoordinator() -> Coordinator {
    Coordinator(parent: self)
  }

  func makeUIView(context: Context) -> WKWebView {
    let userContentController = WKUserContentController()
    userContentController.add(
      WeakHtmlMessageHandler(delegate: context.coordinator),
      name: Self.messageHandlerName
    )

    let config = WKWebViewConfiguration()
    config.userContentController = userContentController
    config.defaultWebpagePreferences.allowsContentJavaScript = true
    config.websiteDataStore = .nonPersistent()

    let webView = WKWebView(frame: .zero, configuration: config)
    webView.navigationDelegate = context.coordinator
    webView.isOpaque = true
    webView.backgroundColor = .white
    webView.scrollView.backgroundColor = .white
    webView.scrollView.isScrollEnabled = interactive
    webView.scrollView.bounces = interactive
    webView.scrollView.showsHorizontalScrollIndicator = interactive
    webView.scrollView.showsVerticalScrollIndicator = interactive

    context.coordinator.loadIfNeeded(on: webView)
    return webView
  }

  func updateUIView(_ uiView: WKWebView, context: Context) {
    context.coordinator.parent = self
    context.coordinator.loadIfNeeded(on: uiView)
  }

  static func dismantleUIView(_ uiView: WKWebView, coordinator: Coordinator) {
    uiView.configuration.userContentController.removeScriptMessageHandler(forName: Self.messageHandlerName)
    uiView.navigationDelegate = nil
  }

  final class Coordinator: NSObject, WKScriptMessageHandler, WKNavigationDelegate {
    var parent: SandboxedHtmlWebView
    private var lastLoadedHtml: String?

    init(parent: SandboxedHtmlWebView) {
      self.parent = parent
    }

    func loadIfNeeded(on webView: WKWebView) {
      guard parent.html != lastLoadedHtml else { return }
      lastLoadedHtml = parent.html
      webView.loadHTMLString(parent.html, baseURL: nil)
    }

    func webView(
      _ webView: WKWebView,
      decidePolicyFor navigationAction: WKNavigationAction
    ) async -> WKNavigationActionPolicy {
      let urlString = navigationAction.request.url?.absoluteString
      if navigationAction.navigationType == .other,
        urlString == nil || urlString == "about:blank"
      {
        return .allow
      }
      return .cancel
    }

    func userContentController(
      _ userContentController: WKUserContentController,
      didReceive message: WKScriptMessage
    ) {
      guard !parent.interactive,
        let body = message.body as? [String: Any],
        let height = (body["height"] as? NSNumber)?.doubleValue,
        height > 0
      else {
        return
      }
      parent.measuredHeight = CGFloat(height)
    }
  }
}

private final class WeakHtmlMessageHandler: NSObject, WKScriptMessageHandler {
  weak var delegate: (any WKScriptMessageHandler)?

  init(delegate: any WKScriptMessageHandler) {
    self.delegate = delegate
  }

  func userContentController(
    _ userContentController: WKUserContentController,
    didReceive message: WKScriptMessage
  ) {
    delegate?.userContentController(userContentController, didReceive: message)
  }
}
