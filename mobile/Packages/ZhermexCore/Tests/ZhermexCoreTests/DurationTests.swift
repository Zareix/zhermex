import Foundation
import Testing
@testable import ZhermexCore

@Suite("DurationFormatting")
struct DurationTests {
  private func makeRun(id: String, status: String, durationMs: Double?) -> RunRecord {
    RunRecord(
      id: id,
      sessionId: "s",
      status: status,
      startedAt: "2026-01-01T00:00:00Z",
      finishedAt: nil,
      error: nil,
      lastSeq: 0,
      modelUsed: nil,
      usage: nil,
      ttftMs: nil,
      turnsCount: nil,
      durationMs: durationMs
    )
  }

  private func makeMessage(id: String, role: MessageRole, runId: String?) -> MessageRecord {
    MessageRecord(
      id: id,
      sessionId: "s",
      runId: runId,
      role: role,
      parts: [],
      usage: nil,
      createdAt: ""
    )
  }

  @Test("Formats sub-second, seconds, minutes, and hours")
  func formatTurnDurationValues() {
    #expect(formatTurnDuration(800) == "0.8s")
    #expect(formatTurnDuration(12_400) == "12s")
    #expect(formatTurnDuration(65_000) == "1m 05s")
    #expect(formatTurnDuration(3_720_000) == "1h 02m")
    #expect(formatTurnDuration(-5) == "0.0s")
  }

  @Test("Live elapsed ticks in whole seconds and clamps clock skew")
  func formatElapsedValues() {
    #expect(formatElapsedSince(startedAtMs: 1_000, nowMs: 1_500) == "0s")
    #expect(formatElapsedSince(startedAtMs: 1_000, nowMs: 13_999) == "12s")
    #expect(formatElapsedSince(startedAtMs: 5_000, nowMs: 1_000) == "0s")
  }

  @Test("Labels the last assistant message of each finished turn only")
  func labelsLastAssistantMessageOfEachTurn() {
    let messages = [
      makeMessage(id: "u1", role: .user, runId: "r1"),
      makeMessage(id: "a1", role: .assistant, runId: "r1"),
      makeMessage(id: "t1", role: .tool, runId: "r1"),
      makeMessage(id: "a2", role: .assistant, runId: "r1"),
      makeMessage(id: "u2", role: .user, runId: "r2"),
      makeMessage(id: "a3", role: .assistant, runId: "r2"),
      makeMessage(id: "u3", role: .user, runId: "r3"),
      makeMessage(id: "a4", role: .assistant, runId: "r3"),
    ]

    let labels = turnDurationLabelsByMessage(
      runs: [
        makeRun(id: "r1", status: "completed", durationMs: 42_000),
        makeRun(id: "r2", status: "cancelled", durationMs: 3_000),
        makeRun(id: "r3", status: "failed", durationMs: 1_000),
      ],
      messages: messages,
      activeRunId: nil,
      lastCompletion: nil
    )

    #expect(labels["a2"] == "Took 42s")
    #expect(labels["a1"] == nil)
    #expect(labels["a3"] == "Stopped after 3s")
    #expect(labels["a4"] == "Failed after 1s")
  }

  @Test("Skips the active run and uses the live event duration before refetch")
  func skipsActiveRunAndUsesLastCompletion() {
    let messages = [
      makeMessage(id: "u1", role: .user, runId: "r1"),
      makeMessage(id: "a1", role: .assistant, runId: "r1"),
      makeMessage(id: "t1", role: .tool, runId: "r1"),
      makeMessage(id: "a2", role: .assistant, runId: "r1"),
      makeMessage(id: "u2", role: .user, runId: "r2"),
      makeMessage(id: "a3", role: .assistant, runId: "r2"),
    ]

    let duringActive = turnDurationLabelsByMessage(
      runs: [
        makeRun(id: "r1", status: "completed", durationMs: 42_000),
        makeRun(id: "r2", status: "running", durationMs: nil),
      ],
      messages: messages,
      activeRunId: "r2",
      lastCompletion: nil
    )
    #expect(duringActive["a3"] == nil)

    let afterCompletion = turnDurationLabelsByMessage(
      runs: [
        makeRun(id: "r1", status: "completed", durationMs: 42_000),
        makeRun(id: "r2", status: "running", durationMs: nil),
      ],
      messages: messages,
      activeRunId: nil,
      lastCompletion: RunCompletionInfo(runId: "r2", durationMs: 7_000)
    )
    #expect(afterCompletion["a3"] == "Took 7s")
  }
}
