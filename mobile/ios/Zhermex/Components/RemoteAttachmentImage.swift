import SwiftUI
import UIKit
import ZhermexCore

final class AttachmentImageCache: @unchecked Sendable {
  static let shared = AttachmentImageCache()

  private let cache: NSCache<NSString, UIImage> = {
    let c = NSCache<NSString, UIImage>()
    c.countLimit = 64
    c.totalCostLimit = 48 * 1024 * 1024
    return c
  }()

  func image(for key: String) -> UIImage? {
    cache.object(forKey: key as NSString)
  }

  func setImage(_ image: UIImage, for key: String) {
    let cost = Int(image.size.width * image.size.height * image.scale * image.scale * 4)
    cache.setObject(image, forKey: key as NSString, cost: cost)
  }
}

struct RemoteAttachmentImage: View {
  enum Source: Hashable {
    case attachmentId(String)
    case remoteURL(URL)
    case localData(Data, cacheKey: String)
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
    switch source {
    case .localData(let data, let key):
      if let cached = AttachmentImageCache.shared.image(for: key) {
        uiImage = cached
        return
      }
      if let decoded = UIImage(data: data) {
        AttachmentImageCache.shared.setImage(decoded, for: key)
        uiImage = decoded
      } else {
        failed = true
      }

    case .attachmentId(let id):
      let key = "att:\(id)"
      if let cached = AttachmentImageCache.shared.image(for: key) {
        uiImage = cached
        return
      }
      do {
        let data = try await ZhermexAPIClient.shared.fetchAttachmentData(id: id)
        if let decoded = UIImage(data: data) {
          AttachmentImageCache.shared.setImage(decoded, for: key)
          uiImage = decoded
        } else {
          failed = true
        }
      } catch {
        failed = true
      }

    case .remoteURL(let url):
      let key = "url:\(url.absoluteString)"
      if let cached = AttachmentImageCache.shared.image(for: key) {
        uiImage = cached
        return
      }
      do {
        let (data, response) = try await URLSession.shared.data(from: url)
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode),
          data.count <= 12 * 1024 * 1024,
          let decoded = UIImage(data: data)
        else {
          failed = true
          return
        }
        AttachmentImageCache.shared.setImage(decoded, for: key)
        uiImage = decoded
      } catch {
        failed = true
      }
    }
  }
}
