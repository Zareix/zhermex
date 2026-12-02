#if targetEnvironment(simulator)
internal import Foundation

enum SimulatorKeychainFallback {
  private static func key(service: String, account: String) -> String {
    return "zhermex.sim_keychain.\(service).\(account)"
  }

  static func getString(service: String, account: String) -> String? {
    return UserDefaults.standard.string(forKey: key(service: service, account: account))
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
#endif
