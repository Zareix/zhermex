import Foundation
import Security

public enum KeychainError: Error, LocalizedError, Sendable, Equatable {
  case osStatus(OSStatus)
  case encodingFailed
  case decodingFailed

  public var errorDescription: String? {
    switch self {
    case .osStatus(let status):
      if let message = SecCopyErrorMessageString(status, nil) as String? {
        return "Keychain error (\(status)): \(message)"
      }
      return "Keychain error (\(status))"
    case .encodingFailed:
      return "Failed to encode keychain value as UTF-8"
    case .decodingFailed:
      return "Failed to decode keychain value as UTF-8"
    }
  }
}

public enum KeychainStore: Sendable {
  public static let service = "com.zhermex.mobile"
  public static let tokenAccount = "auth.bearer_token"
  public static let serverUrlAccount = "settings.server_url"
  public static let profileSlugAccount = "settings.profile_slug"

  public static func getString(service: String = service, account: String) throws -> String? {
    let query: [CFString: Any] = [
      kSecClass: kSecClassGenericPassword,
      kSecAttrService: service,
      kSecAttrAccount: account,
      kSecReturnData: true,
      kSecMatchLimit: kSecMatchLimitOne,
    ]

    var item: CFTypeRef?
    let status = SecItemCopyMatching(query as CFDictionary, &item)
    if status == errSecMissingEntitlement {
      return Fallback.getString(service: service, account: account)
    }
    if status == errSecItemNotFound {
      return Fallback.getString(service: service, account: account)
    }
    guard status == errSecSuccess else {
      throw KeychainError.osStatus(status)
    }
    guard let data = item as? Data, let value = String(data: data, encoding: .utf8) else {
      throw KeychainError.decodingFailed
    }
    return value
  }

  public static func setString(service: String = service, account: String, value: String) throws {
    guard let data = value.data(using: .utf8) else {
      throw KeychainError.encodingFailed
    }

    let query: [CFString: Any] = [
      kSecClass: kSecClassGenericPassword,
      kSecAttrService: service,
      kSecAttrAccount: account,
    ]
    let attributesToUpdate: [CFString: Any] = [
      kSecValueData: data,
      kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
    ]

    let updateStatus = SecItemUpdate(query as CFDictionary, attributesToUpdate as CFDictionary)
    if updateStatus == errSecSuccess {
      _ = Fallback.remove(service: service, account: account)
      return
    }
    if updateStatus == errSecMissingEntitlement {
      Fallback.setString(service: service, account: account, value: value)
      return
    }
    if updateStatus != errSecItemNotFound {
      throw KeychainError.osStatus(updateStatus)
    }

    var addQuery = query
    addQuery[kSecValueData] = data
    addQuery[kSecAttrAccessible] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly

    let addStatus = SecItemAdd(addQuery as CFDictionary, nil)
    if addStatus == errSecMissingEntitlement {
      Fallback.setString(service: service, account: account, value: value)
      return
    }
    guard addStatus == errSecSuccess else {
      throw KeychainError.osStatus(addStatus)
    }
    _ = Fallback.remove(service: service, account: account)
  }

  @discardableResult
  public static func remove(service: String = service, account: String) throws -> Bool {
    let query: [CFString: Any] = [
      kSecClass: kSecClassGenericPassword,
      kSecAttrService: service,
      kSecAttrAccount: account,
    ]

    let status = SecItemDelete(query as CFDictionary)
    if status == errSecMissingEntitlement {
      return Fallback.remove(service: service, account: account)
    }
    if status == errSecItemNotFound {
      return Fallback.remove(service: service, account: account)
    }
    guard status == errSecSuccess else {
      throw KeychainError.osStatus(status)
    }
    _ = Fallback.remove(service: service, account: account)
    return true
  }

  private enum Fallback {
    private static func key(service: String, account: String) -> String {
      "zhermex.sim_keychain.\(service).\(account)"
    }

    static func getString(service: String, account: String) -> String? {
      UserDefaults.standard.string(forKey: key(service: service, account: account))
    }

    static func setString(service: String, account: String, value: String) {
      UserDefaults.standard.set(value, forKey: key(service: service, account: account))
    }

    static func remove(service: String, account: String) -> Bool {
      let storageKey = key(service: service, account: account)
      let existed = UserDefaults.standard.object(forKey: storageKey) != nil
      UserDefaults.standard.removeObject(forKey: storageKey)
      return existed
    }
  }
}
