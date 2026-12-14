import Foundation
import Testing

@testable import ZhermexCore

@Suite("ApnsHelpers & Models")
struct ApnsHelpersTests {
  @Test("Encodes APNs device token bytes to lowercase hex")
  func encodesHexToken() {
    let bytes = Data([0x00, 0x0a, 0x1b, 0xff, 0x42])
    #expect(ApnsHelpers.hexToken(from: bytes) == "000a1bff42")
  }

  @Test("Extracts zhermex deep link from notification userInfo")
  func extractsDeepLinkFromUserInfo() {
    let valid: [AnyHashable: Any] = [
      "aps": ["alert": ["title": "Done", "body": "Ready"]],
      "url": "zhermex://session/sess_42?profile=work"
    ]
    #expect(ApnsHelpers.extractDeepLinkURL(from: valid) == "zhermex://session/sess_42?profile=work")

    let fallback: [AnyHashable: Any] = [
      "session_id": "sess_99",
      "profile": "perso"
    ]
    #expect(ApnsHelpers.extractDeepLinkURL(from: fallback) == "zhermex://session/sess_99?profile=perso")

    let nonZhermex: [AnyHashable: Any] = [
      "url": "https://example.com/not-a-deep-link"
    ]
    #expect(ApnsHelpers.extractDeepLinkURL(from: nonZhermex) == nil)
  }

  @Test("Decodes ApnsDevicesResponse from server JSON")
  func decodesApnsDevicesResponse() throws {
    let json = """
      {
        "devices": [
          {
            "id": "dev_1",
            "user_id": "usr_1",
            "device_token": "0123456789abcdef0123456789abcdef",
            "environment": "sandbox",
            "push_to_start_token": null,
            "label": "iPhone 16",
            "created_at": "2026-12-14T22:00:00Z",
            "updated_at": "2026-12-14T22:05:00Z"
          }
        ]
      }
      """
    let decoded = try JSONDecoder().decode(ApnsDevicesResponse.self, from: Data(json.utf8))
    #expect(decoded.devices.count == 1)
    #expect(decoded.devices[0].environment == .sandbox)
    #expect(decoded.devices[0].label == "iPhone 16")
    #expect(decoded.devices[0].deviceToken == "0123456789abcdef0123456789abcdef")
  }
}
