internal import NitroModules

final class HybridDeepLink: HybridDeepLinkSpec {
  static func consumePendingUrl() throws -> String? {
    return DeepLinkStore.shared.consumePendingUrl()
  }

  static func addOnUrlListener(listener: any Callback<String, Void>) throws -> DeepLinkSubscription {
    return DeepLinkStore.shared.addListener(listener)
  }
}
