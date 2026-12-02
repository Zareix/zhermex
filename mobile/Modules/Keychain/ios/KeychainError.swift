internal import Foundation
internal import Security

enum KeychainError: LocalizedError {
  case encodingFailed
  case decodingFailed
  case osStatus(OSStatus)

  var errorDescription: String? {
    switch self {
    case .encodingFailed:
      return "Failed to encode Keychain value as UTF-8."
    case .decodingFailed:
      return "Failed to decode Keychain value as UTF-8."
    case .osStatus(let status):
      if let message = SecCopyErrorMessageString(status, nil) as String? {
        return "Keychain error (\(status)): \(message)"
      }
      return "Keychain error (\(status))."
    }
  }
}
