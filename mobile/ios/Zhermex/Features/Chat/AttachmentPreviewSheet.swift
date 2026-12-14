import SwiftUI
import UIKit
import ZhermexCore

struct AttachmentPreviewItem: Identifiable, Hashable {
  let id: String
  let remoteId: String?
  let localData: Data?
  let filename: String
  let mimeType: String
  let sizeBytes: Int
  let isImage: Bool

  init(
    id: String = UUID().uuidString,
    remoteId: String? = nil,
    localData: Data? = nil,
    filename: String,
    mimeType: String,
    sizeBytes: Int,
    isImage: Bool
  ) {
    self.id = id
    self.remoteId = remoteId
    self.localData = localData
    self.filename = filename
    self.mimeType = mimeType
    self.sizeBytes = sizeBytes
    self.isImage = isImage
  }
}

struct AttachmentPreviewSheet: View {
  let item: AttachmentPreviewItem

  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.dismiss) private var dismiss

  @State private var exportURL: URL?
  @State private var previewUIImage: UIImage?
  @State private var feedbackMessage: String?
  @State private var feedbackIsError = false

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    NavigationStack {
      ZStack(alignment: .bottom) {
        Group {
          if item.isImage, let source = attachmentSource {
            RemoteAttachmentImage(source: source, contentMode: .fit)
              .contentShape(.contextMenuPreview, RoundedRectangle(cornerRadius: 12, style: .continuous))
              .imageAttachmentContextMenu(source: source, filename: item.filename) { message, isError in
                showFeedback(message, isError: isError)
              }
              .frame(maxWidth: .infinity, maxHeight: .infinity)
              .padding(16)
          } else {
            VStack(spacing: 12) {
              Image(systemName: item.isImage ? "photo" : "doc.fill")
                .font(.system(size: 48))
                .foregroundStyle(palette.textMuted)
              Text(item.filename)
                .font(.headline)
                .foregroundStyle(palette.text)
                .multilineTextAlignment(.center)
              Text(detailLine)
                .font(.subheadline)
                .foregroundStyle(palette.textMuted)
            }
            .padding(24)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
          }
        }

        if let feedbackMessage {
          Text(feedbackMessage)
            .font(.footnote.weight(.medium))
            .foregroundStyle(feedbackIsError ? palette.error : palette.text)
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .background(.ultraThinMaterial, in: Capsule())
            .overlay(
              Capsule()
                .strokeBorder(palette.border, lineWidth: 1)
            )
            .padding(.bottom, 20)
            .transition(.move(edge: .bottom).combined(with: .opacity))
        }
      }
      .animation(.easeInOut(duration: 0.2), value: feedbackMessage)
      .background(palette.background.ignoresSafeArea())
      .navigationTitle(item.filename)
      .navigationSubtitle(detailLine)
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .topBarLeading) {
          exportToolbarItem
        }
        ToolbarItem(placement: .topBarTrailing) {
          Button("Close") {
            dismiss()
          }
        }
      }
      .task(id: item.id) {
        await prepareExport()
      }
    }
  }

  @ViewBuilder
  private var exportToolbarItem: some View {
    if let exportURL {
      if let previewUIImage {
        ShareLink(
          item: exportURL,
          preview: SharePreview(item.filename, image: Image(uiImage: previewUIImage))
        ) {
          Label("Export", systemImage: "square.and.arrow.up")
        }
      } else {
        ShareLink(item: exportURL, preview: SharePreview(item.filename)) {
          Label("Export", systemImage: "square.and.arrow.up")
        }
      }
    } else if attachmentSource != nil {
      ProgressView()
        .controlSize(.small)
    }
  }

  private var detailLine: String {
    item.sizeBytes > 0 ? "\(item.mimeType) · \(formatBytes(item.sizeBytes))" : item.mimeType
  }

  private var attachmentSource: RemoteAttachmentImage.Source? {
    if let data = item.localData {
      return .localData(data, cacheKey: "draft-\(item.id)")
    }
    if let remoteId = item.remoteId {
      return .attachmentId(remoteId)
    }
    return nil
  }

  private func prepareExport() async {
    guard let source = attachmentSource else { return }
    if item.isImage {
      previewUIImage = await source.loadImage()
    }
    exportURL = try? await source.exportFileURL(filename: item.filename)
  }

  private func showFeedback(_ message: String, isError: Bool) {
    feedbackMessage = message
    feedbackIsError = isError
    Task {
      try? await Task.sleep(for: .seconds(1.8))
      if feedbackMessage == message {
        feedbackMessage = nil
      }
    }
  }
}
