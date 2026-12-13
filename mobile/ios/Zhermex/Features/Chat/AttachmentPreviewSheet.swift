import SwiftUI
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

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    NavigationStack {
      Group {
        if item.isImage, let source = imageSource {
          RemoteAttachmentImage(source: source, contentMode: .fit)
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
      .background(palette.background.ignoresSafeArea())
      .navigationTitle(item.filename)
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .topBarLeading) {
          if !detailLine.isEmpty {
            Text(detailLine)
              .font(.caption)
              .foregroundStyle(palette.textMuted)
          }
        }
        ToolbarItem(placement: .topBarTrailing) {
          Button("Close") {
            dismiss()
          }
        }
      }
    }
  }

  private var detailLine: String {
    item.sizeBytes > 0 ? "\(item.mimeType) · \(formatBytes(item.sizeBytes))" : item.mimeType
  }

  private var imageSource: RemoteAttachmentImage.Source? {
    if let data = item.localData {
      return .localData(data, cacheKey: "draft-\(item.id)")
    }
    if let remoteId = item.remoteId {
      return .attachmentId(remoteId)
    }
    return nil
  }
}
