import Foundation
import Testing

@testable import ZhermexCore

@Suite("DeepLinkParser")
struct DeepLinkTests {
  @Test("Parses bare new chat URLs and aliases")
  func bareNewChatAndAliases() {
    #expect(
      parseZhermexDeepLink("zhermex://new")
        == .newChat(prompt: nil, autoSend: false, modelOverride: nil, profileSlug: nil)
    )
    #expect(
      parseZhermexDeepLink("zhermex://chat")
        == .newChat(prompt: nil, autoSend: false, modelOverride: nil, profileSlug: nil)
    )
  }

  @Test("Parses new chat with prompt, auto_send, model, and profile")
  func newChatWithQueryParams() {
    let parsed = parseZhermexDeepLink(
      "zhermex://new?prompt=R%C3%A9sume+ce+texte&auto_send=1&model=claude-sonnet-4&profile=work"
    )
    #expect(
      parsed
        == .newChat(
          prompt: "Résume ce texte",
          autoSend: true,
          modelOverride: "claude-sonnet-4",
          profileSlug: "work"
        )
    )
  }

  @Test("Parses session deep links for Shortcuts and Bark notifications")
  func sessionDeepLinks() {
    #expect(
      parseZhermexDeepLink("zhermex://session/sess_abc123?title=Brief%20matin&profile=perso")
        == .openSession(sessionId: "sess_abc123", title: "Brief matin", profileSlug: "perso")
    )
    #expect(
      parseZhermexDeepLink("zhermex://chat/sess_xyz789")
        == .openSession(sessionId: "sess_xyz789", title: nil, profileSlug: nil)
    )
    #expect(
      parseZhermexDeepLink("zhermex://new?session_id=sess_query")
        == .openSession(sessionId: "sess_query", title: nil, profileSlug: nil)
    )
  }

  @Test("Ignores non-zhermex or malformed URLs")
  func ignoresNonZhermexOrMalformed() {
    #expect(parseZhermexDeepLink("https://example.com/session/123") == nil)
    #expect(parseZhermexDeepLink("zhermex://session/") == nil)
    #expect(parseZhermexDeepLink("zhermex://unknown/path") == nil)
  }

  @Test("Parses Foundation URL overload")
  func urlOverload() throws {
    let url = try #require(URL(string: "zhermex://chat?message=Hello&send=true"))
    #expect(
      parseZhermexDeepLink(url)
        == .newChat(prompt: "Hello", autoSend: true, modelOverride: nil, profileSlug: nil)
    )
  }
}
