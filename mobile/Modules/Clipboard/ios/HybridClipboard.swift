internal import NitroModules
internal import UIKit

final class HybridClipboard: HybridClipboardSpec {
  static func setString(value: String) throws -> Void {
    UIPasteboard.general.string = value
  }

  static func getString() throws -> String? {
    return UIPasteboard.general.string
  }
}
