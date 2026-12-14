import Foundation
import SwiftUI
import UIKit
import WebKit
import ZhermexCore

struct MarkdownMathBlockView: View {
  let latex: String
  let palette: ZhermexPalette
  var isIncomplete: Bool = false

  @Environment(\.colorScheme) private var colorScheme
  @State private var measuredHeight: CGFloat = 44

  var body: some View {
    Group {
      if isIncomplete {
        HStack(spacing: 8) {
          ProgressView()
            .controlSize(.small)
          Text("Rendering equation…")
            .font(.caption)
            .foregroundStyle(palette.textMuted)
        }
        .frame(maxWidth: .infinity, minHeight: 44)
      } else {
        MathWebView(
          mode: .display(latex: latex),
          isDark: colorScheme == .dark,
          measuredHeight: $measuredHeight
        )
        .frame(maxWidth: .infinity)
        .frame(height: max(measuredHeight, 32))
      }
    }
    .padding(.horizontal, 8)
    .padding(.vertical, 4)
    .background(palette.surfaceMuted.opacity(0.6), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    .overlay(
      RoundedRectangle(cornerRadius: 10, style: .continuous)
        .strokeBorder(palette.border.opacity(0.7), lineWidth: 1)
    )
    .contextMenu {
      Button {
        UIPasteboard.general.string = latex
      } label: {
        Label("Copy LaTeX", systemImage: "doc.on.doc")
      }
    }
  }
}

struct MarkdownInlineMathTextView: View {
  let runs: [InlineRun]
  let fontSize: CGFloat
  var boldDefault: Bool = false
  var alignment: TextAlignment = .leading

  @Environment(\.colorScheme) private var colorScheme
  @State private var measuredHeight: CGFloat = 24

  private var plainText: String {
    runs.map { $0.math ? "$\($0.text)$" : $0.text }.joined()
  }

  private var cssAlignment: String {
    switch alignment {
    case .leading: return "left"
    case .center: return "center"
    case .trailing: return "right"
    }
  }

  var body: some View {
    MathWebView(
      mode: .inline(
        runs: runs,
        fontSize: fontSize,
        boldDefault: boldDefault,
        alignment: cssAlignment
      ),
      isDark: colorScheme == .dark,
      measuredHeight: $measuredHeight
    )
    .frame(maxWidth: .infinity)
    .frame(height: max(measuredHeight, ceil(fontSize * 1.45)))
    .contextMenu {
      Button {
        UIPasteboard.general.string = plainText
      } label: {
        Label("Copy", systemImage: "doc.on.doc")
      }
    }
  }
}

private enum MathWebMode: Equatable {
  case display(latex: String)
  case inline(runs: [InlineRun], fontSize: CGFloat, boldDefault: Bool, alignment: String)
}

private struct MathWebView: UIViewRepresentable {
  let mode: MathWebMode
  let isDark: Bool
  @Binding var measuredHeight: CGFloat

  static let messageHandlerName = "zhermexMath"

  func makeCoordinator() -> Coordinator {
    Coordinator(parent: self)
  }

  func makeUIView(context: Context) -> WKWebView {
    let userContentController = WKUserContentController()
    userContentController.add(
      WeakMathMessageHandler(delegate: context.coordinator),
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
    webView.scrollView.isScrollEnabled = false
    webView.scrollView.bounces = false
    webView.scrollView.showsHorizontalScrollIndicator = false
    webView.scrollView.showsVerticalScrollIndicator = false

    context.coordinator.webView = webView
    if let htmlURL = Bundle.main.url(forResource: "math-renderer", withExtension: "html") {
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
    var parent: MathWebView
    weak var webView: WKWebView?
    private var isReady = false
    private var lastSignature: RenderSignature?

    private struct RenderSignature: Equatable {
      let mode: MathWebMode
      let isDark: Bool
    }

    init(parent: MathWebView) {
      self.parent = parent
    }

    func renderIfNeeded() {
      guard isReady, let webView else { return }
      let signature = RenderSignature(mode: parent.mode, isDark: parent.isDark)
      guard signature != lastSignature else { return }
      lastSignature = signature

      switch parent.mode {
      case .display(let latex):
        let payload: [String: Any] = [
          "latex": latex,
          "dark": parent.isDark
        ]
        evaluate(function: "window.zhermexRenderMathBlock", payload: payload, on: webView)

      case .inline(let runs, let fontSize, let boldDefault, let alignment):
        let encodedRuns: [[String: Any]] = runs.map { run in
          var entry: [String: Any] = [
            "text": run.text,
            "bold": run.bold,
            "italic": run.italic,
            "strikethrough": run.strikethrough,
            "code": run.code,
            "math": run.math
          ]
          if let link = run.link {
            entry["link"] = link
          }
          return entry
        }
        let payload: [String: Any] = [
          "runs": encodedRuns,
          "dark": parent.isDark,
          "fontSize": Double(fontSize),
          "boldDefault": boldDefault,
          "align": alignment
        ]
        evaluate(function: "window.zhermexRenderInlineMath", payload: payload, on: webView)
      }
    }

    private func evaluate(function: String, payload: [String: Any], on webView: WKWebView) {
      guard let data = try? JSONSerialization.data(withJSONObject: payload),
        let json = String(data: data, encoding: .utf8)
      else {
        return
      }
      webView.evaluateJavaScript("\(function)(\(json));", completionHandler: nil)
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
        scheme == "http" || scheme == "https" || scheme == "mailto"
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
        if let height = (body["height"] as? NSNumber)?.doubleValue, height > 0 {
          parent.measuredHeight = CGFloat(height)
        }

      default:
        break
      }
    }
  }
}

private final class WeakMathMessageHandler: NSObject, WKScriptMessageHandler {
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
