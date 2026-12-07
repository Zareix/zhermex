internal import Foundation
internal import NitroModules
internal import ObjectiveC.runtime
internal import PhotosUI
internal import UIKit
internal import UniformTypeIdentifiers

private typealias PickedPromise = Promise___AttachmentPicker__SwiftContainer_swift__Array___AttachmentPicker__PickedAttachment_

// MARK: - Temp directory & file helpers

private enum AttachmentStorage {
  static func tempDirectory() throws -> URL {
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("zhermex-picked", isDirectory: true)
    if !FileManager.default.fileExists(atPath: dir.path) {
      try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }
    return dir
  }

  static func sanitizeFilename(_ raw: String, fallbackExt: String) -> String {
    let last = (raw as NSString).lastPathComponent
    let cleaned = last
      .replacingOccurrences(of: "/", with: "_")
      .replacingOccurrences(of: "\\", with: "_")
      .trimmingCharacters(in: .whitespacesAndNewlines)
    if cleaned.isEmpty || cleaned == "." || cleaned == ".." {
      return "attachment-\(timestampString()).\(fallbackExt)"
    }
    return cleaned
  }

  static func timestampString() -> String {
    let f = DateFormatter()
    f.locale = Locale(identifier: "en_US_POSIX")
    f.dateFormat = "yyyyMMdd-HHmmss"
    return f.string(from: Date())
  }

  static func isSafeInlineImageMime(_ mime: String) -> Bool {
    switch mime.lowercased() {
    case "image/png", "image/jpeg", "image/webp", "image/gif":
      return true
    default:
      return false
    }
  }

  static func writeData(
    _ data: Data,
    filename: String,
    mimeType: String,
    isImage: Bool
  ) throws -> PickedAttachment {
    let dir = try tempDirectory()
    let ext = (filename as NSString).pathExtension
    let uniqueName = ext.isEmpty ? UUID().uuidString : "\(UUID().uuidString).\(ext)"
    let dest = dir.appendingPathComponent(uniqueName)
    try data.write(to: dest, options: .atomic)
    return PickedAttachment(
      path: dest.path,
      filename: filename,
      mimeType: mimeType,
      sizeBytes: Double(data.count),
      isImage: isImage
    )
  }

  static func copyFile(from sourceURL: URL, suggestedName: String? = nil) throws -> PickedAttachment {
    let dir = try tempDirectory()
    let rawName = suggestedName ?? sourceURL.lastPathComponent
    let rawExt = (rawName as NSString).pathExtension.lowercased()
    let srcExt = sourceURL.pathExtension.lowercased()
    let ext = rawExt.isEmpty ? srcExt : rawExt
    let mime = UTType(filenameExtension: ext)?.preferredMIMEType ?? "application/octet-stream"
    var safeName = sanitizeFilename(rawName, fallbackExt: ext.isEmpty ? "bin" : ext)
    if (safeName as NSString).pathExtension.isEmpty && !ext.isEmpty {
      safeName = "\(safeName).\(ext)"
    }

    // Transcode HEIC/HEIF/TIFF/BMP images to JPEG so all vision providers accept them.
    if mime.hasPrefix("image/") && !isSafeInlineImageMime(mime),
       let data = try? Data(contentsOf: sourceURL),
       let image = UIImage(data: data),
       let jpeg = image.jpegData(compressionQuality: 0.9)
    {
      let base = (safeName as NSString).deletingPathExtension
      return try writeData(jpeg, filename: "\(base).jpg", mimeType: "image/jpeg", isImage: true)
    }

    let uniqueName = ext.isEmpty ? UUID().uuidString : "\(UUID().uuidString).\(ext)"
    let dest = dir.appendingPathComponent(uniqueName)
    if FileManager.default.fileExists(atPath: dest.path) {
      try FileManager.default.removeItem(at: dest)
    }
    try FileManager.default.copyItem(at: sourceURL, to: dest)
    let attrs = try FileManager.default.attributesOfItem(atPath: dest.path)
    let size = (attrs[.size] as? NSNumber)?.doubleValue ?? 0
    return PickedAttachment(
      path: dest.path,
      filename: safeName,
      mimeType: mime,
      sizeBytes: size,
      isImage: isSafeInlineImageMime(mime)
    )
  }

  static func writeUIImage(_ image: UIImage, prefix: String) throws -> PickedAttachment {
    // Use PNG for small/lossless screenshots, JPEG for larger photos.
    let pixelCount = Int(image.size.width * image.scale * image.size.height * image.scale)
    if pixelCount <= 2_500_000, let png = image.pngData() {
      let name = "\(prefix)-\(timestampString()).png"
      return try writeData(png, filename: name, mimeType: "image/png", isImage: true)
    }
    guard let jpeg = image.jpegData(compressionQuality: 0.9) else {
      throw NSError(domain: "AttachmentPicker", code: 2, userInfo: [NSLocalizedDescriptionKey: "Failed to encode image"])
    }
    let name = "\(prefix)-\(timestampString()).jpg"
    return try writeData(jpeg, filename: name, mimeType: "image/jpeg", isImage: true)
  }

  static func removeIfTemp(path: String) {
    let trimmed = path.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else { return }
    let tempPrefix = FileManager.default.temporaryDirectory
      .appendingPathComponent("zhermex-picked", isDirectory: true)
      .standardizedFileURL.path
    let target = URL(fileURLWithPath: trimmed).standardizedFileURL
    guard target.path.hasPrefix(tempPrefix) else { return }
    try? FileManager.default.removeItem(at: target)
  }
}

// MARK: - Top-most UIViewController presentation (waits for dismissing sheets)

private func presentWhenReady(_ viewController: UIViewController, attemptsRemaining: Int = 20, onUnavailable: @escaping () -> Void) {
  let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
  let keyWindow = scenes
    .flatMap(\.windows)
    .first(where: \.isKeyWindow) ?? scenes.flatMap(\.windows).first
  guard var top = keyWindow?.rootViewController else {
    onUnavailable()
    return
  }
  while let presented = top.presentedViewController {
    if presented.isBeingDismissed {
      if let coordinator = presented.transitionCoordinator {
        coordinator.animate(alongsideTransition: nil) { _ in
          DispatchQueue.main.async {
            presentWhenReady(viewController, attemptsRemaining: attemptsRemaining - 1, onUnavailable: onUnavailable)
          }
        }
        return
      }
      if attemptsRemaining > 0 {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) {
          presentWhenReady(viewController, attemptsRemaining: attemptsRemaining - 1, onUnavailable: onUnavailable)
        }
      } else {
        onUnavailable()
      }
      return
    }
    top = presented
  }
  top.present(viewController, animated: true)
}

// MARK: - Clipboard media helpers & UITextView paste interception

private enum ClipboardReader {
  static func hasMediaAttachment() -> Bool {
    let pb = UIPasteboard.general
    if pb.hasImages {
      return true
    }
    for provider in pb.itemProviders {
      if provider.hasItemConformingToTypeIdentifier(UTType.image.identifier)
        || provider.hasItemConformingToTypeIdentifier(UTType.pdf.identifier)
        || provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier)
      {
        return true
      }
    }
    return false
  }

  static func readAttachments(completion: @escaping ([PickedAttachment]) -> Void) {
    let pb = UIPasteboard.general

    // Fast path: direct UIImage(s) on pasteboard (screenshots, copied photos).
    if let images = pb.images, !images.isEmpty {
      DispatchQueue.global(qos: .userInitiated).async {
        var out: [PickedAttachment] = []
        for (idx, img) in images.enumerated() {
          let prefix = images.count > 1 ? "pasted-image-\(idx + 1)" : "pasted-image"
          if let item = try? AttachmentStorage.writeUIImage(img, prefix: prefix) {
            out.append(item)
          }
        }
        DispatchQueue.main.async {
          completion(out)
        }
      }
      return
    }

    // Fallback: inspect itemProviders (e.g. copied files / PDFs / images from Files app).
    let providers = pb.itemProviders
    guard !providers.isEmpty else {
      completion([])
      return
    }

    let group = DispatchGroup()
    let lock = NSLock()
    var collected: [PickedAttachment] = []

    for provider in providers {
      let typeIds: [UTType] = [.png, .jpeg, .webP, .gif, .image, .pdf, .fileURL]
      guard let matchedType = typeIds.first(where: { provider.hasItemConformingToTypeIdentifier($0.identifier) }) else {
        continue
      }
      group.enter()
      provider.loadFileRepresentation(forTypeIdentifier: matchedType.identifier) { url, _ in
        defer { group.leave() }
        guard let url else { return }
        if let item = try? AttachmentStorage.copyFile(from: url, suggestedName: provider.suggestedName) {
          lock.lock()
          collected.append(item)
          lock.unlock()
        }
      }
    }

    group.notify(queue: .main) {
      completion(collected)
    }
  }
}

private enum AttachmentPasteHook {
  private static var installed = false
  private static var listener: (any Callback<[PickedAttachment], Void>)?

  static var hasListener: Bool {
    listener != nil
  }

  static func setListener(_ callback: (any Callback<[PickedAttachment], Void>)?) {
    listener = callback
    if callback != nil {
      installIfNeeded()
    }
  }

  static func emit(_ items: [PickedAttachment]) {
    guard !items.isEmpty, let cb = listener else { return }
    cb.callAndForget(items)
  }

  private static func installIfNeeded() {
    guard !installed else { return }
    installed = true

    let cls: AnyClass = UITextView.self
    swizzle(
      cls,
      original: #selector(UIResponder.canPerformAction(_:withSender:)),
      replacement: #selector(UITextView.zhermex_canPerformAction(_:withSender:))
    )
    swizzle(
      cls,
      original: #selector(UIResponderStandardEditActions.paste(_:)),
      replacement: #selector(UITextView.zhermex_paste(_:))
    )
  }

  private static func swizzle(_ cls: AnyClass, original: Selector, replacement: Selector) {
    guard
      let origMethod = class_getInstanceMethod(cls, original),
      let replMethod = class_getInstanceMethod(cls, replacement)
    else {
      return
    }
    method_exchangeImplementations(origMethod, replMethod)
  }
}

private extension UITextView {
  @objc func zhermex_canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
    if action == #selector(UIResponderStandardEditActions.paste(_:)),
       isEditable,
       AttachmentPasteHook.hasListener,
       ClipboardReader.hasMediaAttachment()
    {
      return true
    }
    return zhermex_canPerformAction(action, withSender: sender)
  }

  @objc func zhermex_paste(_ sender: Any?) {
    if isEditable,
       AttachmentPasteHook.hasListener,
       ClipboardReader.hasMediaAttachment()
    {
      ClipboardReader.readAttachments { items in
        AttachmentPasteHook.emit(items)
      }
      return
    }
    zhermex_paste(sender)
  }
}

// MARK: - Picker delegates

private final class PhotoPickerCoordinator: NSObject, PHPickerViewControllerDelegate, UIAdaptivePresentationControllerDelegate {
  private let onFinish: ([PickedAttachment]) -> Void
  private var finished = false

  init(onFinish: @escaping ([PickedAttachment]) -> Void) {
    self.onFinish = onFinish
  }

  private func complete(_ items: [PickedAttachment]) {
    guard !finished else { return }
    finished = true
    onFinish(items)
  }

  func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
    complete([])
  }

  func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
    picker.dismiss(animated: true)
    guard !results.isEmpty else {
      complete([])
      return
    }

    let group = DispatchGroup()
    let lock = NSLock()
    var indexed: [(Int, PickedAttachment)] = []

    for (index, result) in results.enumerated() {
      let provider = result.itemProvider
      let preferredTypes: [UTType] = [.png, .jpeg, .webP, .gif, .image]
      if let matched = preferredTypes.first(where: { provider.hasItemConformingToTypeIdentifier($0.identifier) }) {
        group.enter()
        provider.loadFileRepresentation(forTypeIdentifier: matched.identifier) { url, _ in
          defer { group.leave() }
          if let url, let item = try? AttachmentStorage.copyFile(from: url, suggestedName: provider.suggestedName) {
            lock.lock()
            indexed.append((index, item))
            lock.unlock()
          }
        }
      } else if provider.canLoadObject(ofClass: UIImage.self) {
        group.enter()
        provider.loadObject(ofClass: UIImage.self) { object, _ in
          defer { group.leave() }
          if let image = object as? UIImage,
             let item = try? AttachmentStorage.writeUIImage(image, prefix: "photo")
          {
            lock.lock()
            indexed.append((index, item))
            lock.unlock()
          }
        }
      }
    }

    group.notify(queue: .main) {
      let sorted = indexed.sorted { $0.0 < $1.0 }.map(\.1)
      self.complete(sorted)
    }
  }
}

private final class DocumentPickerCoordinator: NSObject, UIDocumentPickerDelegate, UIAdaptivePresentationControllerDelegate {
  private let onFinish: ([PickedAttachment]) -> Void
  private var finished = false

  init(onFinish: @escaping ([PickedAttachment]) -> Void) {
    self.onFinish = onFinish
  }

  private func complete(_ items: [PickedAttachment]) {
    guard !finished else { return }
    finished = true
    onFinish(items)
  }

  func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
    complete([])
  }

  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
    complete([])
  }

  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    DispatchQueue.global(qos: .userInitiated).async {
      var out: [PickedAttachment] = []
      for url in urls {
        let accessed = url.startAccessingSecurityScopedResource()
        defer { if accessed { url.stopAccessingSecurityScopedResource() } }
        if let item = try? AttachmentStorage.copyFile(from: url) {
          out.append(item)
        }
      }
      DispatchQueue.main.async {
        self.complete(out)
      }
    }
  }
}

// MARK: - HybridAttachmentPicker

final class HybridAttachmentPicker: HybridAttachmentPickerSpec {
  private var activePhotoCoordinator: PhotoPickerCoordinator?
  private var activeDocCoordinator: DocumentPickerCoordinator?

  func pickImages(maxSelection: Double) throws -> any Promise<[PickedAttachment]> {
    let promise = PickedPromise.pending()
    let limit = max(1, Int(maxSelection.rounded()))
    DispatchQueue.main.async { [weak self] in
      guard let self else {
        promise.resolve(result: [])
        return
      }
      var config = PHPickerConfiguration(photoLibrary: .shared())
      config.filter = .images
      config.selectionLimit = limit
      let picker = PHPickerViewController(configuration: config)
      let coordinator = PhotoPickerCoordinator { [weak self] items in
        self?.activePhotoCoordinator = nil
        promise.resolve(result: items)
      }
      self.activePhotoCoordinator = coordinator
      picker.delegate = coordinator
      picker.presentationController?.delegate = coordinator
      presentWhenReady(picker) { [weak self] in
        self?.activePhotoCoordinator = nil
        promise.resolve(result: [])
      }
    }
    return promise
  }

  func pickFiles(maxSelection: Double) throws -> any Promise<[PickedAttachment]> {
    let promise = PickedPromise.pending()
    let allowMultiple = Int(maxSelection.rounded()) > 1
    DispatchQueue.main.async { [weak self] in
      guard let self else {
        promise.resolve(result: [])
        return
      }
      let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.item], asCopy: true)
      picker.allowsMultipleSelection = allowMultiple
      let coordinator = DocumentPickerCoordinator { [weak self] items in
        self?.activeDocCoordinator = nil
        promise.resolve(result: items)
      }
      self.activeDocCoordinator = coordinator
      picker.delegate = coordinator
      picker.presentationController?.delegate = coordinator
      presentWhenReady(picker) { [weak self] in
        self?.activeDocCoordinator = nil
        promise.resolve(result: [])
      }
    }
    return promise
  }

  func hasClipboardAttachment() throws -> Bool {
    if Thread.isMainThread {
      return ClipboardReader.hasMediaAttachment()
    }
    return DispatchQueue.main.sync {
      ClipboardReader.hasMediaAttachment()
    }
  }

  func readClipboardAttachments() throws -> any Promise<[PickedAttachment]> {
    let promise = PickedPromise.pending()
    DispatchQueue.main.async {
      ClipboardReader.readAttachments { items in
        promise.resolve(result: items)
      }
    }
    return promise
  }

  func setOnPasteAttachments(callback: (any Callback<[PickedAttachment], Void>)?) throws -> Void {
    DispatchQueue.main.async {
      AttachmentPasteHook.setListener(callback)
    }
  }

  func removeTempFile(path: String) throws -> Void {
    AttachmentStorage.removeIfTemp(path: path)
  }
}
