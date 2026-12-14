import CryptoKit
import Photos
import SwiftUI
import UIKit
import UniformTypeIdentifiers
import ZhermexCore

final class AttachmentImageCache: @unchecked Sendable {
  static let shared = AttachmentImageCache()

  private let imageCache: NSCache<NSString, UIImage> = {
    let c = NSCache<NSString, UIImage>()
    c.countLimit = 64
    c.totalCostLimit = 48 * 1024 * 1024
    return c
  }()

  private let dataCache: NSCache<NSString, NSData> = {
    let c = NSCache<NSString, NSData>()
    c.countLimit = 48
    c.totalCostLimit = 32 * 1024 * 1024
    return c
  }()

  func image(for key: String) -> UIImage? {
    imageCache.object(forKey: key as NSString)
  }

  func setImage(_ image: UIImage, for key: String) {
    let cost = Int(image.size.width * image.size.height * image.scale * image.scale * 4)
    imageCache.setObject(image, forKey: key as NSString, cost: cost)
  }

  func data(for key: String) -> Data? {
    dataCache.object(forKey: key as NSString) as Data?
  }

  func setData(_ data: Data, for key: String) {
    dataCache.setObject(data as NSData, forKey: key as NSString, cost: data.count)
  }
}

enum AttachmentActionError: LocalizedError {
  case downloadFailed
  case invalidImage
  case photoPermissionDenied

  var errorDescription: String? {
    switch self {
    case .downloadFailed: "Failed to load attachment."
    case .invalidImage: "Unsupported image format."
    case .photoPermissionDenied: "Allow Photos access in Settings to save images."
    }
  }
}

struct ExportableImageAttachment: Transferable {
  let source: RemoteAttachmentImage.Source
  let filename: String

  static var transferRepresentation: some TransferRepresentation {
    FileRepresentation(exportedContentType: .image) { item in
      let url = try await item.source.exportFileURL(filename: item.filename)
      return SentTransferredFile(url)
    }
  }
}

enum AttachmentMediaActions {
  @MainActor
  static func copyImage(from source: RemoteAttachmentImage.Source) async throws {
    guard let image = await source.loadImage() else {
      throw AttachmentActionError.invalidImage
    }
    UIPasteboard.general.image = image
  }

  static func saveImageToPhotos(from source: RemoteAttachmentImage.Source) async throws {
    guard let image = await source.loadImage() else {
      throw AttachmentActionError.invalidImage
    }
    let status = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
    guard status == .authorized || status == .limited else {
      throw AttachmentActionError.photoPermissionDenied
    }
    try await PHPhotoLibrary.shared().performChanges {
      PHAssetChangeRequest.creationRequestForAsset(from: image)
    }
  }
}

struct RemoteAttachmentImage: View {
  enum Source: Hashable, Sendable {
    case attachmentId(String)
    case remoteURL(URL)
    case localData(Data, cacheKey: String)

    var cacheKey: String {
      switch self {
      case .attachmentId(let id): "att:\(id)"
      case .remoteURL(let url): "url:\(url.absoluteString)"
      case .localData(_, let key): key
      }
    }

    func loadData() async throws -> Data {
      if let cached = AttachmentImageCache.shared.data(for: cacheKey) {
        return cached
      }
      let data: Data
      switch self {
      case .localData(let local, _):
        data = local
      case .attachmentId(let id):
        data = try await ZhermexAPIClient.shared.fetchAttachmentData(id: id)
      case .remoteURL(let url):
        let (fetched, response) = try await URLSession.shared.data(from: url)
        guard let http = response as? HTTPURLResponse,
          (200..<300).contains(http.statusCode),
          fetched.count <= 12 * 1024 * 1024
        else {
          throw AttachmentActionError.downloadFailed
        }
        data = fetched
      }
      AttachmentImageCache.shared.setData(data, for: cacheKey)
      return data
    }

    func loadImage() async -> UIImage? {
      if let cached = AttachmentImageCache.shared.image(for: cacheKey) {
        return cached
      }
      guard let data = try? await loadData(), let decoded = UIImage(data: data) else {
        return nil
      }
      AttachmentImageCache.shared.setImage(decoded, for: cacheKey)
      return decoded
    }

    func exportFileURL(filename: String) async throws -> URL {
      let data = try await loadData()
      let safeName = Self.sanitizedFilename(filename)
      let digest = SHA256.hash(data: Data(cacheKey.utf8))
        .prefix(12)
        .map { String(format: "%02x", $0) }
        .joined()
      let dir = FileManager.default.temporaryDirectory
        .appendingPathComponent("zhermex-export", isDirectory: true)
        .appendingPathComponent(digest, isDirectory: true)
      try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
      let fileURL = dir.appendingPathComponent(safeName, isDirectory: false)
      try data.write(to: fileURL, options: .atomic)
      return fileURL
    }

    private static func sanitizedFilename(_ raw: String) -> String {
      let leaf = (raw as NSString).lastPathComponent
        .trimmingCharacters(in: .whitespacesAndNewlines)
      guard !leaf.isEmpty, leaf != ".", leaf != ".." else {
        return "attachment"
      }
      return leaf
    }
  }

  let source: Source
  var contentMode: ContentMode = .fill

  @State private var uiImage: UIImage?
  @State private var failed = false
  @Environment(\.colorScheme) private var colorScheme

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    Group {
      if let uiImage {
        Image(uiImage: uiImage)
          .resizable()
          .aspectRatio(contentMode: contentMode)
      } else if failed {
        ZStack {
          palette.surfaceMuted
          Image(systemName: "photo")
            .foregroundStyle(palette.textMuted)
        }
      } else {
        ZStack {
          palette.surfaceMuted
          ProgressView()
            .controlSize(.small)
        }
      }
    }
    .task(id: source) {
      await load()
    }
  }

  private func load() async {
    failed = false
    if let decoded = await source.loadImage() {
      uiImage = decoded
    } else {
      failed = true
    }
  }
}

extension View {
  func imageAttachmentContextMenu(
    source: RemoteAttachmentImage.Source,
    filename: String,
    onFeedback: ((String, Bool) -> Void)? = nil
  ) -> some View {
    contextMenu {
      Button {
        Task {
          do {
            try await AttachmentMediaActions.copyImage(from: source)
            onFeedback?("Copied", false)
          } catch {
            onFeedback?(error.localizedDescription, true)
          }
        }
      } label: {
        Label("Copy Image", systemImage: "doc.on.doc")
      }

      Button {
        Task {
          do {
            try await AttachmentMediaActions.saveImageToPhotos(from: source)
            onFeedback?("Saved to Photos", false)
          } catch {
            onFeedback?(error.localizedDescription, true)
          }
        }
      } label: {
        Label("Save to Photos", systemImage: "square.and.arrow.down")
      }

      ShareLink(
        item: ExportableImageAttachment(source: source, filename: filename),
        preview: SharePreview(filename)
      ) {
        Label("Share", systemImage: "square.and.arrow.up")
      }
    }
  }
}
