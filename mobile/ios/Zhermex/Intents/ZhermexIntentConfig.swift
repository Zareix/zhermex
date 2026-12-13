import Foundation
import Security

nonisolated struct ZhermexIntentConfig: Sendable {
  let serverUrl: String
  let token: String
  let profileSlug: String?

  private static let keychainService = "com.zhermex.mobile"
  private static let tokenAccount = "auth.bearer_token"
  private static let serverUrlAccount = "settings.server_url"
  private static let profileSlugAccount = "settings.profile_slug"
  private static let defaultServerUrl = "http://localhost:8787"

  static func load() throws -> ZhermexIntentConfig {
    guard
      let rawToken = readKeychain(account: tokenAccount)?
        .trimmingCharacters(in: .whitespacesAndNewlines),
      !rawToken.isEmpty
    else {
      throw ZhermexIntentError.notAuthenticated
    }

    let rawServerUrl = readKeychain(account: serverUrlAccount) ?? defaultServerUrl
    let normalizedUrl = normalizeServerUrl(rawServerUrl)
    let profileSlug = readKeychain(account: profileSlugAccount)?
      .trimmingCharacters(in: .whitespacesAndNewlines)

    return ZhermexIntentConfig(
      serverUrl: normalizedUrl,
      token: rawToken,
      profileSlug: (profileSlug?.isEmpty == false) ? profileSlug : nil
    )
  }

  private static func normalizeServerUrl(_ raw: String) -> String {
    var trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    while trimmed.hasSuffix("/") {
      trimmed.removeLast()
    }
    if trimmed.isEmpty {
      return defaultServerUrl
    }
    let lower = trimmed.lowercased()
    if lower.hasPrefix("http://") || lower.hasPrefix("https://") {
      return trimmed
    }
    return "http://\(trimmed)"
  }

  private static func readKeychain(account: String) -> String? {
    let query: [CFString: Any] = [
      kSecClass: kSecClassGenericPassword,
      kSecAttrService: keychainService,
      kSecAttrAccount: account,
      kSecReturnData: true,
      kSecMatchLimit: kSecMatchLimitOne
    ]

    var item: CFTypeRef?
    let status = SecItemCopyMatching(query as CFDictionary, &item)
    if status == errSecSuccess, let data = item as? Data,
      let value = String(data: data, encoding: .utf8)
    {
      return value
    }

    #if targetEnvironment(simulator)
      if status == errSecMissingEntitlement || status == errSecItemNotFound {
        let fallbackKey = "zhermex.sim_keychain.\(keychainService).\(account)"
        return UserDefaults.standard.string(forKey: fallbackKey)
      }
    #endif

    return nil
  }
}

nonisolated enum ZhermexIntentError: Error, CustomLocalizedStringResourceConvertible, Sendable {
  case notAuthenticated
  case invalidServerUrl
  case emptyPrompt
  case httpError(status: Int, message: String)
  case invalidResponse
  case runFailed(String)
  case runCancelled
  case emptyReply

  var localizedStringResource: LocalizedStringResource {
    switch self {
    case .notAuthenticated:
      return "Ouvre d'abord l'application Zhermex pour te connecter à ton serveur."
    case .invalidServerUrl:
      return "L'URL du serveur Zhermex configurée est invalide."
    case .emptyPrompt:
      return "Le message envoyé à Zhermex ne peut pas être vide."
    case .httpError(let status, let message):
      return "Erreur serveur Zhermex (HTTP \(status)) : \(message)"
    case .invalidResponse:
      return "Réponse inattendue du serveur Zhermex."
    case .runFailed(let message):
      return "Échec de l'exécution Zhermex : \(message)"
    case .runCancelled:
      return "L'exécution Zhermex a été annulée."
    case .emptyReply:
      return "Zhermex a terminé sans retourner de réponse texte."
    }
  }
}
