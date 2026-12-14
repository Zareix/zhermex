import Foundation
import SwiftUI
import UIKit
import WebKit
import ZhermexCore

struct MermaidDiagramView: View {
  let code: String
  let palette: ZhermexPalette
  var isIncomplete: Bool = false

  @Environment(\.colorScheme) private var colorScheme
  @State private var showSource = false
  @State private var showFullscreen = false
  @State private var copied = false
  @State private var diagramType = ""
  @State private var errorMessage: String?
  @State private var measuredHeight: CGFloat = 140

  private var titleLabel: String {
    diagramType.isEmpty ? "mermaid" : "mermaid · \(diagramType)"
  }

  private var hasDiagram: Bool {
    !isIncomplete && errorMessage == nil
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      headerBar

      Divider()
        .overlay(palette.border)

      if isIncomplete {
        HStack(spacing: 8) {
          ProgressView()
            .controlSize(.small)
          Text("Rendering diagram…")
            .font(.caption)
            .foregroundStyle(palette.textMuted)
        }
        .frame(maxWidth: .infinity, minHeight: 80)
        .background(palette.surface)
      } else if let errorMessage {
        VStack(alignment: .leading, spacing: 0) {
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
          .padding(.vertical, 8)
          .background(palette.error.opacity(0.08))

          Divider()
            .overlay(palette.border)

          sourceCodeView
        }
      } else if showSource {
        sourceCodeView
      } else {
        MermaidWebView(
          code: code,
          isDark: colorScheme == .dark,
          interactive: false,
          measuredHeight: $measuredHeight,
          diagramType: $diagramType,
          errorMessage: $errorMessage
        )
        .frame(maxWidth: .infinity)
        .frame(height: min(max(measuredHeight, 80), 460))
        .background(palette.surface)
      }
    }
    .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
    .overlay(
      RoundedRectangle(cornerRadius: 10, style: .continuous)
        .strokeBorder(palette.border, lineWidth: 1)
    )
    .onChange(of: code) { _, _ in
      errorMessage = nil
    }
    .sheet(isPresented: $showFullscreen) {
      MermaidFullscreenSheet(
        code: code,
        title: titleLabel,
        palette: palette
      )
    }
  }

  private var headerBar: some View {
    HStack(spacing: 10) {
      HStack(spacing: 5) {
        Image(systemName: "point.3.connected.trianglepath.dotted")
          .font(.caption)
          .foregroundStyle(palette.textMuted)
        Text(titleLabel)
          .font(.caption.monospaced().weight(.medium))
          .foregroundStyle(palette.textMuted)
          .lineLimit(1)
      }

      Spacer()

      if !isIncomplete && errorMessage == nil {
        Button {
          showSource.toggle()
        } label: {
          Image(systemName: showSource ? "eye" : "chevron.left.forwardslash.chevron.right")
            .font(.caption.weight(.medium))
            .foregroundStyle(palette.textMuted)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(showSource ? "Show rendered diagram" : "Show Mermaid source")
      }

      if hasDiagram {
        Button {
          showFullscreen = true
        } label: {
          Image(systemName: "arrow.up.left.and.arrow.down.right")
            .font(.caption.weight(.medium))
            .foregroundStyle(palette.textMuted)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Expand diagram")
      }

      Button {
        UIPasteboard.general.string = code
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
      .disabled(isIncomplete)
    }
    .padding(.horizontal, 12)
    .padding(.vertical, 8)
    .background(palette.codeHeaderBg)
  }

  private var sourceCodeView: some View {
    ScrollView(.horizontal, showsIndicators: true) {
      Text(highlightedMermaidCode())
        .font(.system(.footnote, design: .monospaced))
        .lineSpacing(3)
        .textSelection(.enabled)
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
    .background(palette.codeBg)
  }

  private func highlightedMermaidCode() -> AttributedString {
    let tokens = SyntaxHighlighter.highlight(code, language: "mermaid")
    var out = AttributedString()
    for token in tokens {
      var piece = AttributedString(token.text)
      piece.foregroundColor = palette.syntax.color(for: token.kind)
      out.append(piece)
    }
    return out
  }
}

private struct MermaidFullscreenSheet: View {
  let code: String
  let title: String
  let palette: ZhermexPalette

  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.dismiss) private var dismiss
  @State private var copied = false
  @State private var dummyHeight: CGFloat = 0
  @State private var dummyType = ""
  @State private var dummyError: String?

  var body: some View {
    NavigationStack {
      MermaidWebView(
        code: code,
        isDark: colorScheme == .dark,
        interactive: true,
        measuredHeight: $dummyHeight,
        diagramType: $dummyType,
        errorMessage: $dummyError
      )
      .background(palette.surface)
      .navigationTitle(title)
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .topBarLeading) {
          Button {
            UIPasteboard.general.string = code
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

private struct MermaidWebView: UIViewRepresentable {
  let code: String
  let isDark: Bool
  let interactive: Bool
  @Binding var measuredHeight: CGFloat
  @Binding var diagramType: String
  @Binding var errorMessage: String?

  static let messageHandlerName = "zhermexMermaid"

  func makeCoordinator() -> Coordinator {
    Coordinator(parent: self)
  }

  func makeUIView(context: Context) -> WKWebView {
    let userContentController = WKUserContentController()
    userContentController.add(
      WeakMermaidMessageHandler(delegate: context.coordinator),
      name: Self.messageHandlerName
    )

    let config = WKWebViewConfiguration()
    config.userContentController = userContentController
    config.defaultWebpagePreferences.allowsContentJavaScript = true

    let webView = WKWebView(frame: .zero, configuration: config)
    webView.navigationDelegate = context.coordinator
    webView.isOpaque = false
    webView.backgroundColor = .clear
    webView.scrollView.backgroundColor = .clear
    webView.scrollView.isScrollEnabled = interactive
    webView.scrollView.bounces = interactive
    webView.scrollView.showsHorizontalScrollIndicator = false
    webView.scrollView.showsVerticalScrollIndicator = false

    context.coordinator.webView = webView
    if let htmlURL = Bundle.main.url(forResource: "mermaid-renderer", withExtension: "html") {
      webView.loadFileURL(htmlURL, allowingReadAccessTo: htmlURL.deletingLastPathComponent())
    }
    return webView
  }

  func updateUIView(_ uiView: WKWebView, context: Context) {
    context.coordinator.parent = self
    context.coordinator.renderIfNeeded()
  }

  static func dismantleUIView(_ uiView: WKWebView, coordinator: Coordinator) {
    uiView.configuration.userContentController.removeScriptMessageHandler(forName: Self.messageHandlerName)
    uiView.navigationDelegate = nil
    coordinator.webView = nil
  }

  final class Coordinator: NSObject, WKScriptMessageHandler, WKNavigationDelegate {
    var parent: MermaidWebView
    weak var webView: WKWebView?
    private var isReady = false
    private var lastSignature: RenderSignature?

    private struct RenderSignature: Equatable {
      let code: String
      let isDark: Bool
      let interactive: Bool
    }

    init(parent: MermaidWebView) {
      self.parent = parent
    }

    func renderIfNeeded() {
      guard isReady, let webView else { return }
      let signature = RenderSignature(
        code: parent.code,
        isDark: parent.isDark,
        interactive: parent.interactive
      )
      guard signature != lastSignature else { return }
      lastSignature = signature

      let payload: [String: Any] = [
        "code": parent.code,
        "dark": parent.isDark,
        "interactive": parent.interactive
      ]
      guard let data = try? JSONSerialization.data(withJSONObject: payload),
        let json = String(data: data, encoding: .utf8)
      else {
        return
      }
      webView.evaluateJavaScript("window.zhermexRenderMermaid(\(json));", completionHandler: nil)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation?) {
      if !isReady {
        isReady = true
        renderIfNeeded()
      }
    }

    func webView(
      _ webView: WKWebView,
      decidePolicyFor navigationAction: WKNavigationAction
    ) async -> WKNavigationActionPolicy {
      guard let url = navigationAction.request.url else {
        return .allow
      }
      if url.isFileURL || url.absoluteString == "about:blank" {
        return .allow
      }
      if navigationAction.navigationType == .linkActivated,
        let scheme = url.scheme?.lowercased(),
        scheme == "http" || scheme == "https"
      {
        await UIApplication.shared.open(url)
      }
      return .cancel
    }

    func userContentController(
      _ userContentController: WKUserContentController,
      didReceive message: WKScriptMessage
    ) {
      guard let body = message.body as? [String: Any],
        let status = body["status"] as? String
      else {
        return
      }

      switch status {
      case "ready":
        isReady = true
        renderIfNeeded()

      case "ok":
        if let type = body["diagramType"] as? String, !type.isEmpty {
          parent.diagramType = type
        }
        if let height = (body["height"] as? NSNumber)?.doubleValue, height > 0 {
          parent.measuredHeight = CGFloat(height)
        }
        parent.errorMessage = nil

      case "resize":
        if let height = (body["height"] as? NSNumber)?.doubleValue, height > 0 {
          parent.measuredHeight = CGFloat(height)
        }

      case "error":
        let messageText = (body["message"] as? String) ?? "Failed to render Mermaid diagram"
        parent.errorMessage = messageText

      default:
        break
      }
    }
  }
}

private final class WeakMermaidMessageHandler: NSObject, WKScriptMessageHandler {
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
