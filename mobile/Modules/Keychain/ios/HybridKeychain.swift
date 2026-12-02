internal import Foundation
internal import NitroModules
internal import Security

final class HybridKeychain: HybridKeychainSpec {
  static func getString(service: String, account: String) throws -> String? {
    let query: [CFString: Any] = [
      kSecClass: kSecClassGenericPassword,
      kSecAttrService: service,
      kSecAttrAccount: account,
      kSecReturnData: true,
      kSecMatchLimit: kSecMatchLimitOne,
    ]

    var item: CFTypeRef?
    let status = SecItemCopyMatching(query as CFDictionary, &item)
    if status == errSecItemNotFound {
      return nil
    }
    #if targetEnvironment(simulator)
    if status == errSecMissingEntitlement {
      return SimulatorKeychainFallback.getString(service: service, account: account)
    }
    #endif
    guard status == errSecSuccess else {
      throw KeychainError.osStatus(status)
    }
    guard let data = item as? Data, let value = String(data: data, encoding: .utf8) else {
      throw KeychainError.decodingFailed
    }
    return value
  }

  static func setString(service: String, account: String, value: String) throws -> Void {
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
      return
    }
    #if targetEnvironment(simulator)
    if updateStatus == errSecMissingEntitlement {
      SimulatorKeychainFallback.setString(service: service, account: account, value: value)
      return
    }
    #endif
    if updateStatus != errSecItemNotFound {
      throw KeychainError.osStatus(updateStatus)
    }

    var addQuery = query
    addQuery[kSecValueData] = data
    addQuery[kSecAttrAccessible] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly

    let addStatus = SecItemAdd(addQuery as CFDictionary, nil)
    #if targetEnvironment(simulator)
    if addStatus == errSecMissingEntitlement {
      SimulatorKeychainFallback.setString(service: service, account: account, value: value)
      return
    }
    #endif
    guard addStatus == errSecSuccess else {
      throw KeychainError.osStatus(addStatus)
    }
  }

  static func remove(service: String, account: String) throws -> Bool {
    let query: [CFString: Any] = [
      kSecClass: kSecClassGenericPassword,
      kSecAttrService: service,
      kSecAttrAccount: account,
    ]

    let status = SecItemDelete(query as CFDictionary)
    if status == errSecItemNotFound {
      return false
    }
    #if targetEnvironment(simulator)
    if status == errSecMissingEntitlement {
      return SimulatorKeychainFallback.remove(service: service, account: account)
    }
    #endif
    guard status == errSecSuccess else {
      throw KeychainError.osStatus(status)
    }
    return true
  }
}
