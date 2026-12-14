import Foundation
import Testing

@testable import ZhermexCore

@Suite("CronSessionViewHelpers")
struct CronSessionViewHelpersTests {

  private func makeSession(
    source: String = "cron", cronId: String? = "cron-1", title: String = "[Cron] Daily News"
  )
    -> SessionRecord
  {
    SessionRecord(
      id: "s1",
      title: title,
      source: source,
      cronId: cronId,
      modelOverride: nil,
      archived: false,
      summary: nil,
      summaryThroughMessageId: nil,
      createdAt: "2026-12-14T22:56:27Z",
      updatedAt: "2026-12-14T22:56:27Z"
    )
  }

  private func makeMessage(id: String, role: MessageRole, parts: [ContentPart]) -> MessageRecord {
    MessageRecord(
      id: id,
      sessionId: "s1",
      runId: "r1",
      role: role,
      parts: parts,
      usage: nil,
      createdAt: "2026-12-14T22:56:27Z"
    )
  }

  @Test("Detects cron sessions by source or cronId")
  func detectsCronSessions() {
    #expect(isCronSession(makeSession(source: "cron", cronId: nil)))
    #expect(isCronSession(makeSession(source: "chat", cronId: "cron-1")))
    #expect(!isCronSession(makeSession(source: "chat", cronId: nil)))
    #expect(!isCronSession(nil))
  }

  @Test("Cleans [Cron] title prefix safely")
  func cleansTitlePrefix() {
    #expect(cleanCronTitle("[Cron] Daily News") == "Daily News")
    #expect(cleanCronTitle("[cron]   Dealabs Top 10") == "Dealabs Top 10")
    #expect(cleanCronTitle("[Cron]") == "[Cron]")
    #expect(cleanCronTitle("Briefing") == "Briefing")
    #expect(cleanCronTitle("") == "Cron result")
  }

  @Test("Defaults to simplified until user sends a follow-up")
  func defaultsToSimplifiedUntilFollowUp() {
    let cron = makeSession()
    let chat = makeSession(source: "chat", cronId: nil)
    let initial = [
      makeMessage(id: "m1", role: .user, parts: [.text("run")]),
      makeMessage(id: "m2", role: .assistant, parts: [.text("output")])
    ]
    let followUp = initial + [makeMessage(id: "m3", role: .user, parts: [.text("more details")])]

    #expect(defaultCronViewMode(session: cron, messages: initial) == .simplified)
    #expect(defaultCronViewMode(session: cron, messages: followUp) == .thread)
    #expect(defaultCronViewMode(session: chat, messages: initial) == .thread)
  }

  @Test("Selects last assistant message with text or attachments")
  func selectsLastRenderableAssistantMessage() {
    let messages = [
      makeMessage(id: "m1", role: .user, parts: [.text("prompt")]),
      makeMessage(
        id: "m2",
        role: .assistant,
        parts: [.thinking("plan"), .toolCall(id: "t1", name: "terminal", arguments: .object([:]))]
      ),
      makeMessage(
        id: "m3",
        role: .assistant,
        parts: [
          .thinking("draft"),
          .text("Final output"),
          .attachment(id: "a1", filename: "chart.html", mimeType: "text/html", sizeBytes: 512)
        ]
      ),
      makeMessage(id: "m4", role: .assistant, parts: [.thinking("wrap up")])
    ]

    #expect(selectCronOutputMessage(from: messages)?.id == "m3")
  }

  @Test("Treats attachment-only and embed_url-only assistant messages as valid output")
  func acceptsAttachmentAndEmbedOnlyOutput() {
    let attMessages = [
      makeMessage(id: "m1", role: .user, parts: [.text("chart")]),
      makeMessage(
        id: "m2",
        role: .assistant,
        parts: [.attachment(id: "a1", filename: "chart.png", mimeType: "image/png", sizeBytes: 1024)]
      )
    ]
    #expect(selectCronOutputMessage(from: attMessages)?.id == "m2")

    let embedMessages = [
      makeMessage(id: "m1", role: .user, parts: [.text("briefing")]),
      makeMessage(
        id: "m2",
        role: .assistant,
        parts: [.embedUrl("https://news.raphael-catarino.fr/briefing/2026-12-15/")]
      )
    ]
    #expect(selectCronOutputMessage(from: embedMessages)?.id == "m2")
  }

  @Test("Validates safe http/https embed URLs and rejects unsafe schemes or credentials")
  func validatesSafeEmbedUrls() {
    let ok = parseSafeEmbedUrl("https://news.raphael-catarino.fr/briefing/2026-12-15/")
    #expect(ok?.label == "news.raphael-catarino.fr/briefing/2026-12-15/")

    #expect(parseSafeEmbedUrl("http://localhost:8787/health")?.label == "localhost:8787/health")
    #expect(parseSafeEmbedUrl("javascript:alert(1)") == nil)
    #expect(parseSafeEmbedUrl("data:text/html,<h1>x</h1>") == nil)
    #expect(parseSafeEmbedUrl("file:///etc/passwd") == nil)
    #expect(parseSafeEmbedUrl("https://user:pass@example.com/secret") == nil)
    #expect(parseSafeEmbedUrl("") == nil)
  }
}
