internal import Foundation
internal import UIKit

final class SelectableTextLinkDelegate: NSObject, UITextViewDelegate {
  private static let allowedSchemes: Set<String> = ["http", "https", "mailto"]

  private func openIfAllowed(_ url: URL) {
    guard let scheme = url.scheme?.lowercased(), Self.allowedSchemes.contains(scheme) else {
      return
    }
    UIApplication.shared.open(url, options: [:], completionHandler: nil)
  }

  @available(iOS 17.0, *)
  func textView(
    _ textView: UITextView,
    primaryActionFor textItem: UITextItem,
    defaultAction: UIAction
  ) -> UIAction? {
    if case let .link(url) = textItem.content {
      return UIAction { [weak self] _ in
        self?.openIfAllowed(url)
      }
    }
    return defaultAction
  }

  func textView(
    _ textView: UITextView,
    shouldInteractWith URL: URL,
    in characterRange: NSRange,
    interaction: UITextItemInteraction
  ) -> Bool {
    if interaction == .invokeDefaultAction {
      openIfAllowed(URL)
      return false
    }
    return true
  }
}
