import Foundation
import SwiftUI
import UIKit
import WebKit
import ZhermexCore

/// Renders an external `MEDIA:<url>` directive as an inline interactive web embed
/// with fullscreen modal, Safari open, and copy URL controls.
struct EmbedUrlView: View {
  let rawUrl: String
  let tall: Bool
  let palette: ZhermexPalette

  @State private var showFullscreen = false
  @State private var copied = false
  @State private var isLoading = true
  @State private var loadError: String?

  init(rawUrl: String, tall: Bool = false, palette: ZhermexPalette) {
    self.rawUrl = rawUrl
    self.tall = tall
    self.palette = palette
  }

  var body: some View {
    if let parsed = parseSafeEmbedUrl(rawUrl) {
      VStack(alignment: .leading, spacing: 0) {
        headerBar(url: parsed.url, label: parsed.label)

        Divider()
          .overlay(palette.border)

        ZStack {
          ExternalEmbedWebView(
            url: parsed.url,
            isLoading: $isLoading,
            loadError: $loadError
          )
          .frame(maxWidth: .infinity)
          .frame(height: tall ? 560 : 420)
          .background(Color.white)

          if let loadError {
            VStack(spacing: 10) {
              Label("Unable to embed page", systemImage: "exclamationmark.triangle.fill")
                .font(.caption.weight(.semibold))
                .foregroundStyle(palette.error)
              Text(loadError)
                .font(.caption2)
                .foregroundStyle(palette.textMuted)
                .multilineTextAlignment(.center)
                .lineLimit(3)
              Link(destination: parsed.url) {
                Label("Open in Safari", systemImage: "safari")
                  .font(.caption.weight(.medium))
              }
              .buttonStyle(.glass)
              .controlSize(.small)
            }
            .padding(16)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(palette.surface)
          } else if isLoading {
            HStack(spacing: 8) {
              ProgressView()
                .controlSize(.small)
              Text("Loading page…")
                .font(.caption)
                .foregroundStyle(palette.textMuted)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(palette.surface.opacity(0.92), in: Capsule())
          }
        }
      }
      .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
      .overlay(
        RoundedRectangle(cornerRadius: 10, style: .continuous)
          .strokeBorder(palette.border, lineWidth: 1)
      )
      .sheet(isPresented: $showFullscreen) {
        EmbedUrlFullscreenSheet(url: parsed.url, label: parsed.label)
      }
    } else {
      HStack(alignment: .top, spacing: 6) {
        Image(systemName: "exclamationmark.triangle.fill")
          .font(.caption)
          .foregroundStyle(palette.error)
        Text("Unsupported embed URL: \(rawUrl)")
          .font(.caption)
          .foregroundStyle(palette.error)
          .fixedSize(horizontal: false, vertical: true)
      }
      .padding(10)
      .frame(maxWidth: .infinity, alignment: .leading)
      .background(palette.error.opacity(0.08), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }
  }

  private func headerBar(url: URL, label: String) -> some View {
    HStack(spacing: 10) {
      HStack(spacing: 5) {
        Image(systemName: "globe")
          .font(.caption)
          .foregroundStyle(palette.textMuted)
        Text(label)
          .font(.caption.monospaced().weight(.medium))
          .foregroundStyle(palette.textMuted)
          .lineLimit(1)
      }

      Spacer()

      Button {
        showFullscreen = true
      } label: {
        Image(systemName: "arrow.up.left.and.arrow.down.right")
          .font(.caption.weight(.medium))
          .foregroundStyle(palette.textMuted)
      }
      .buttonStyle(.plain)
      .accessibilityLabel("Expand embedded page")

      Link(destination: url) {
        Image(systemName: "arrow.up.right.square")
          .font(.caption.weight(.medium))
          .foregroundStyle(palette.textMuted)
      }
      .accessibilityLabel("Open in Safari")

      Button {
        UIPasteboard.general.string = url.absoluteString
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
    .padding(.horizontal, 12)
    .padding(.vertical, 8)
    .background(palette.codeHeaderBg)
  }
}

private struct EmbedUrlFullscreenSheet: View {
  let url: URL
  let label: String

  @Environment(\.dismiss) private var dismiss
  @State private var isLoading = true
  @State private var loadError: String?

  var body: some View {
    NavigationStack {
      ZStack {
        ExternalEmbedWebView(
          url: url,
          isLoading: $isLoading,
          loadError: $loadError
        )
        .background(Color.white)

        if isLoading && loadError == nil {
          ProgressView()
        }
      }
      .navigationTitle(label)
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .topBarLeading) {
          Link(destination: url) {
            Label("Open", systemImage: "safari")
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

private struct ExternalEmbedWebView: UIViewRepresentable {
  let url: URL
  @Binding var isLoading: Bool
  @Binding var loadError: String?

  func makeCoordinator() -> Coordinator {
    Coordinator(parent: self)
  }

  func makeUIView(context: Context) -> WKWebView {
    let config = WKWebViewConfiguration()
    config.websiteDataStore = .nonPersistent()
    config.defaultWebpagePreferences.allowsContentJavaScript = true

    let webView = WKWebView(frame: .zero, configuration: config)
    webView.navigationDelegate = context.coordinator
    webView.allowsBackForwardNavigationGestures = true
    webView.isOpaque = true
    webView.backgroundColor = .white
    webView.scrollView.backgroundColor = .white

    context.coordinator.loadIfNeeded(on: webView)
    return webView
  }

  func updateUIView(_ uiView: WKWebView, context: Context) {
    context.coordinator.parent = self
    context.coordinator.loadIfNeeded(on: uiView)
  }

  static func dismantleUIView(_ uiView: WKWebView, coordinator: Coordinator) {
    uiView.navigationDelegate = nil
    uiView.stopLoading()
  }

  final class Coordinator: NSObject, WKNavigationDelegate {
    var parent: ExternalEmbedWebView
    private var lastLoadedUrl: URL?

    init(parent: ExternalEmbedWebView) {
      self.parent = parent
    }

    func loadIfNeeded(on webView: WKWebView) {
      guard parent.url != lastLoadedUrl else { return }
      lastLoadedUrl = parent.url
      parent.loadError = nil
      parent.isLoading = true
      webView.load(URLRequest(url: parent.url))
    }

    func webView(
      _ webView: WKWebView,
      decidePolicyFor navigationAction: WKNavigationAction
    ) async -> WKNavigationActionPolicy {
      guard let scheme = navigationAction.request.url?.scheme?.lowercased() else {
        return .cancel
      }
      if scheme == "http" || scheme == "https" || scheme == "about" {
        return .allow
      }
      return .cancel
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation?) {
      parent.isLoading = false
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation?, withError error: Error) {
      let nsError = error as NSError
      if nsError.domain == NSURLErrorDomain && nsError.code == NSURLErrorCancelled { return }
      parent.isLoading = false
      parent.loadError = error.localizedDescription
    }

    func webView(
      _ webView: WKWebView,
      didFailProvisionalNavigation navigation: WKNavigation?,
      withError error: Error
    ) {
      let nsError = error as NSError
      if nsError.domain == NSURLErrorDomain && nsError.code == NSURLErrorCancelled { return }
      parent.isLoading = false
      parent.loadError = error.localizedDescription
    }
  }
}
