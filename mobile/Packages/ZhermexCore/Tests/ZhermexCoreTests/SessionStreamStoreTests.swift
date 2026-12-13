import Foundation
import Observation
import Testing
import ZhermexCore

// MARK: - Test Helpers

private let testSessionId = "ses_test"
private let testRunId = "run_1"
private let testTimestamp = "2026-01-01T00:00:00.000Z"

@MainActor
private final class SeqGenerator {
  private var nextValue = 0
  func next() -> Int {
    nextValue += 1
    return nextValue
  }
}

@MainActor
private func makeEvent(
  seq: SeqGenerator,
  runId: String = testRunId,
  payload: SessionEvent.Payload
) -> SessionEvent {
  SessionEvent(
    seq: seq.next(),
    runId: runId,
    sessionId: testSessionId,
    timestamp: testTimestamp,
    payload: payload
  )
}

private func thinkingChunks(_ count: Int, prefix: String = "chunk") -> [String] {
  (0..<count).map { "\(prefix)-\($0);" }
}

private final class SignalCounter: @unchecked Sendable {
  private let lock = NSLock()
  private var value = 0

  func increment() {
    lock.lock()
    value += 1
    lock.unlock()
  }

  var count: Int {
    lock.lock()
    defer { lock.unlock() }
    return value
  }

  func reset() {
    lock.lock()
    value = 0
    lock.unlock()
  }
}

private func decodeRunRecord(_ json: String) throws -> RunRecord {
  let data = Data(json.utf8)
  return try JSONDecoder().decode(RunRecord.self, from: data)
}

// MARK: - SessionStreamStore Tests

@Suite("SessionStreamStore")
@MainActor
struct SessionStreamStoreTests {

  @Test("50 collapsed thinking_delta after first token produce zero observation invalidations")
  func collapsedThinkingCost() {
    let store = SessionStreamStore()
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))

    let chunks = thinkingChunks(50)
    let firstMetaSignal = SignalCounter()
    let firstLiveSignal = SignalCounter()

    withObservationTracking {
      _ = store.isRunning
      _ = store.activeRunId
      _ = store.hasLiveContent
    } onChange: {
      firstMetaSignal.increment()
    }

    withObservationTracking {
      _ = store.hasThinking
      _ = store.thinking
      _ = store.thinkingChars
      _ = store.thinkingDone
      _ = store.thinkingExpanded
    } onChange: {
      firstLiveSignal.increment()
    }

    // First token flips hasThinking only; meta flags are already active from run_started.
    _ = store.apply(makeEvent(seq: seq, payload: .thinkingDelta(delta: chunks[0])))

    #expect(firstLiveSignal.count == 1)
    #expect(firstMetaSignal.count == 0)
    #expect(store.hasThinking == true)
    #expect(store.thinking == "")
    #expect(store.thinkingChars == 0)
    #expect(store.thinkingDone == false)
    #expect(store.thinkingExpanded == false)

    // Watch all observable properties while applying the remaining 49 collapsed deltas.
    let collapsedLiveSignal = SignalCounter()
    let collapsedMetaSignal = SignalCounter()

    withObservationTracking {
      _ = store.hasThinking
      _ = store.thinking
      _ = store.thinkingChars
      _ = store.thinkingDone
      _ = store.thinkingExpanded
      _ = store.text
      _ = store.toolCalls
    } onChange: {
      collapsedLiveSignal.increment()
    }

    withObservationTracking {
      _ = store.connected
      _ = store.isRunning
      _ = store.activeRunId
      _ = store.activeModel
      _ = store.hasLiveContent
      _ = store.error
      _ = store.runStartedAt
      _ = store.lastCompletion
    } onChange: {
      collapsedMetaSignal.increment()
    }

    for chunk in chunks.dropFirst() {
      _ = store.apply(makeEvent(seq: seq, payload: .thinkingDelta(delta: chunk)))
    }

    #expect(collapsedLiveSignal.count == 0)
    #expect(collapsedMetaSignal.count == 0)

    let expectedFull = chunks.joined()
    #expect(store.fullThinkingText == expectedFull)
    #expect(store.fullThinkingText.count == expectedFull.count)
    #expect(store.isRunning == true)
    #expect(store.hasLiveContent == true)
    #expect(store.activeRunId == testRunId)
  }

  @Test("expanding thinking reveals full accumulated text immediately, then coalesces deltas")
  func expandingThinking() async throws {
    let store = SessionStreamStore(deltaFlushIntervalMs: 30)
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))
    let chunks = thinkingChunks(50)
    for chunk in chunks {
      _ = store.apply(makeEvent(seq: seq, payload: .thinkingDelta(delta: chunk)))
    }

    let full = chunks.joined()
    #expect(store.thinking == "")

    let expandLiveSignal = SignalCounter()
    withObservationTracking {
      _ = store.thinking
      _ = store.thinkingChars
      _ = store.thinkingExpanded
    } onChange: {
      expandLiveSignal.increment()
    }

    store.setThinkingExpanded(true)

    #expect(expandLiveSignal.count == 1)
    #expect(store.thinkingExpanded == true)
    #expect(store.thinking == full)
    #expect(store.thinkingChars == full.count)
    #expect(store.hasThinking == true)

    // Leading edge: first delta flushes synchronously.
    _ = store.apply(makeEvent(seq: seq, payload: .thinkingDelta(delta: "d0")))
    #expect(store.thinking == "\(full)d0")

    // 7 rapid deltas are buffered: not visible immediately.
    for index in 1..<8 {
      _ = store.apply(makeEvent(seq: seq, payload: .thinkingDelta(delta: "d\(index)")))
    }
    #expect(store.thinking == "\(full)d0")

    try await Task.sleep(for: .milliseconds(80))

    #expect(store.thinking == "\(full)d0d1d2d3d4d5d6d7")
  }

  @Test("text_delta finalizes collapsed thinking and keeps text collapsed")
  func thinkingDoneTransition() {
    let store = SessionStreamStore()
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))
    for chunk in thinkingChunks(20) {
      _ = store.apply(makeEvent(seq: seq, payload: .thinkingDelta(delta: chunk)))
    }

    let rawThinking = store.fullThinkingText
    #expect(!rawThinking.isEmpty)
    #expect(store.thinkingDone == false)

    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: "Hello")))

    #expect(store.thinkingDone == true)
    #expect(store.thinkingChars == rawThinking.count)
    #expect(store.thinking == "")
    #expect(store.thinkingExpanded == false)
    #expect(store.text == "Hello")
  }

  @Test("text_delta leading flush immediately, then single trailing flush for rapid burst")
  func textDeltaThrottling() async throws {
    let store = SessionStreamStore(deltaFlushIntervalMs: 30)
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))

    // Leading edge: flushed synchronously.
    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: "a")))
    #expect(store.text == "a")

    // 10 rapid deltas inside interval: buffered.
    for index in 0..<10 {
      _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: "\(index)")))
    }
    #expect(store.text == "a")

    try await Task.sleep(for: .milliseconds(80))

    #expect(store.text == "a0123456789")
  }

  @Test("huge bursts flush eagerly instead of waiting for timer")
  func hugeBurstEagerFlush() {
    let store = SessionStreamStore(deltaFlushIntervalMs: 10_000)
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))

    let huge = String(repeating: "x", count: 65_000)
    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: huge)))

    #expect(store.text.count == huge.count)
  }

  @Test("flushNow immediately reveals buffered deltas")
  func flushNowImmediate() {
    let store = SessionStreamStore(deltaFlushIntervalMs: 10_000)
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))
    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: "lead")))
    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: " buffered")))
    #expect(store.text == "lead")

    store.flushNow()
    #expect(store.text == "lead buffered")
  }

  @Test("collapsed tool_output emits nothing, expansion reveals everything, then coalesces")
  func collapsedToolOutput() async throws {
    let store = SessionStreamStore(deltaFlushIntervalMs: 30)
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))
    _ = store.apply(
      makeEvent(
        seq: seq,
        payload: .toolStarted(
          toolCallId: "tc_1",
          name: "terminal",
          arguments: .object(["command": .string("ls")])
        )
      )
    )

    let toolWatchSignal = SignalCounter()
    withObservationTracking {
      _ = store.toolCalls
    } onChange: {
      toolWatchSignal.increment()
    }

    let chunks = thinkingChunks(20, prefix: "out")
    for chunk in chunks {
      _ = store.apply(makeEvent(seq: seq, payload: .toolOutput(toolCallId: "tc_1", chunk: chunk)))
    }

    #expect(toolWatchSignal.count == 0)
    #expect(store.tool(for: "tc_1")?.output == "")
    #expect(store.toolCalls.first?.output == "")
    #expect(store.tool(for: "tc_1")?.status == .running)
    #expect(store.isToolExpanded("tc_1") == false)
    #expect(store.toolOutput(for: "tc_1") == chunks.joined())

    store.setToolExpanded("tc_1", expanded: true)

    #expect(store.isToolExpanded("tc_1") == true)
    #expect(store.tool(for: "tc_1")?.output == chunks.joined())
    #expect(store.toolCalls.first?.output == chunks.joined())

    // Expanded: leading flush then coalesced trailing flush.
    for index in 0..<5 {
      _ = store.apply(
        makeEvent(seq: seq, payload: .toolOutput(toolCallId: "tc_1", chunk: "x\(index)"))
      )
    }
    #expect(store.tool(for: "tc_1")?.output == "\(chunks.joined())x0")

    try await Task.sleep(for: .milliseconds(80))

    #expect(store.tool(for: "tc_1")?.output == "\(chunks.joined())x0x1x2x3x4")

    _ = store.apply(
      makeEvent(
        seq: seq,
        payload: .toolFinished(toolCallId: "tc_1", content: "final output", isError: false)
      )
    )
    #expect(store.tool(for: "tc_1")?.status == .done)
    #expect(store.tool(for: "tc_1")?.output == "final output")
    #expect(store.toolCalls.first?.status == .done)
    #expect(store.toolCalls.first?.output == "final output")

    _ = store.apply(
      makeEvent(
        seq: seq,
        payload: .toolFinished(toolCallId: "tc_1", content: "boom", isError: true)
      )
    )
    #expect(store.tool(for: "tc_1")?.status == .error)
    #expect(store.tool(for: "tc_1")?.output == "boom")
  }

  @Test("tool_started flushes buffered text first and cancels stale timer")
  func toolStartedFlushesPendingText() async throws {
    let store = SessionStreamStore(deltaFlushIntervalMs: 30)
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))
    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: "leading")))
    #expect(store.text == "leading")

    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: " trailing")))
    #expect(store.text == "leading")

    _ = store.apply(
      makeEvent(
        seq: seq,
        payload: .toolStarted(
          toolCallId: "tc_9",
          name: "search",
          arguments: .object(["query": .string("x")])
        )
      )
    )

    #expect(store.text == "leading trailing")
    #expect(store.toolCalls.map(\.id) == ["tc_9"])

    let postStructuralSignal = SignalCounter()
    withObservationTracking {
      _ = store.text
    } onChange: {
      postStructuralSignal.increment()
    }

    try await Task.sleep(for: .milliseconds(80))

    #expect(postStructuralSignal.count == 0)
    #expect(store.text == "leading trailing")
  }

  @Test("message_committed flushes buffered deltas first")
  func messageCommittedFlushesPending() {
    let store = SessionStreamStore(deltaFlushIntervalMs: 30)
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))
    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: "lead")))
    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: " buffered")))
    #expect(store.text == "lead")

    let applied = store.apply(
      makeEvent(seq: seq, payload: .messageCommitted(messageId: "m-user", role: .user))
    )

    #expect(applied.onMessageCommitted == true)
    #expect(store.text == "lead buffered")
  }

  @Test("run_completed flushes buffered deltas before settling")
  func runCompletedFlushesPending() async throws {
    let store = SessionStreamStore(deltaFlushIntervalMs: 30)
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))
    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: "lead")))
    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: " tail")))
    #expect(store.text == "lead")

    _ = store.apply(
      makeEvent(seq: seq, payload: .runCompleted(usage: nil, durationMs: 10))
    )

    #expect(store.text == "lead tail")

    let postSettleSignal = SignalCounter()
    withObservationTracking {
      _ = store.text
    } onChange: {
      postSettleSignal.increment()
    }

    try await Task.sleep(for: .milliseconds(80))

    #expect(postSettleSignal.count == 0)
    #expect(store.text == "lead tail")
  }

  @Test("assistant commit freezes live text until acknowledgeCommittedMessages")
  func assistantCommitFreezeAndAck() {
    let store = SessionStreamStore()
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))
    _ = store.apply(makeEvent(seq: seq, payload: .thinkingDelta(delta: "pondering")))
    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: "final answer")))

    #expect(store.text == "final answer")
    #expect(store.hasThinking == true)
    #expect(store.thinkingDone == true)

    let applied = store.apply(
      makeEvent(seq: seq, payload: .messageCommitted(messageId: "m1", role: .assistant))
    )
    #expect(applied.onMessageCommitted == true)

    // Frozen until acknowledged.
    #expect(store.text == "final answer")
    #expect(store.hasThinking == true)
    #expect(store.fullThinkingText == "pondering")

    store.acknowledgeCommittedMessages(["other-message"])
    #expect(store.text == "final answer")

    store.acknowledgeCommittedMessages(["m1"])

    #expect(store.text == "")
    #expect(store.hasThinking == false)
    #expect(store.thinkingDone == false)
    #expect(store.fullThinkingText == "")
  }

  @Test("new text_delta before ack clears old turn and starts fresh")
  func newTextDeltaBeforeAckClearsOldTurn() async throws {
    let store = SessionStreamStore()
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))
    _ = store.apply(makeEvent(seq: seq, payload: .thinkingDelta(delta: "old thinking")))
    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: "old answer")))
    _ = store.apply(
      makeEvent(seq: seq, payload: .messageCommitted(messageId: "m1", role: .assistant))
    )
    #expect(store.text == "old answer")

    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: "fresh answer")))

    #expect(store.fullThinkingText == "")
    #expect(store.hasThinking == false)

    try await Task.sleep(for: .milliseconds(150))

    #expect(store.text == "fresh answer")
    #expect(!store.text.contains("old"))
    #expect(store.fullThinkingText == "")
    #expect(store.hasThinking == false)

    // Stale commit id was dropped by the fresh turn.
    store.acknowledgeCommittedMessages(["m1"])
    #expect(store.text == "fresh answer")
  }

  @Test("user and tool message_committed never freeze or clear assistant text")
  func userAndToolCommitDoNotFreeze() {
    for role in [MessageRole.user, MessageRole.tool] {
      let store = SessionStreamStore()
      defer { store.dispose() }
      let seq = SeqGenerator()

      _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))
      _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: "assistant draft")))
      #expect(store.text == "assistant draft")

      let applied = store.apply(
        makeEvent(seq: seq, payload: .messageCommitted(messageId: "m-\(role.rawValue)", role: role))
      )
      #expect(applied.onMessageCommitted == true)
      #expect(store.text == "assistant draft")

      store.acknowledgeCommittedMessages(["m-\(role.rawValue)"])
      #expect(store.text == "assistant draft")
    }
  }

  @Test("run_completed keeps live content frozen until clearSettledLive")
  func runCompletedFreezeAndClear() {
    let store = SessionStreamStore()
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))
    _ = store.apply(makeEvent(seq: seq, payload: .thinkingDelta(delta: "hmm")))
    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: "done text")))
    _ = store.apply(
      makeEvent(
        seq: seq,
        payload: .toolStarted(
          toolCallId: "tc_1",
          name: "terminal",
          arguments: .object(["command": .string("ls")])
        )
      )
    )

    let applied = store.apply(
      makeEvent(seq: seq, payload: .runCompleted(usage: nil, durationMs: 1234))
    )

    #expect(applied.onRunSettled == true)
    #expect(store.isRunning == false)
    #expect(store.activeRunId == nil)
    #expect(store.runStartedAt == nil)
    #expect(store.lastCompletion == RunCompletionInfo(runId: testRunId, durationMs: 1234))
    #expect(store.hasLiveContent == true)

    #expect(store.text == "done text")
    #expect(store.hasThinking == true)
    #expect(store.thinkingDone == true)
    #expect(store.toolCalls.map(\.id) == ["tc_1"])

    store.clearSettledLive()

    #expect(store.hasLiveContent == false)
    #expect(store.lastCompletion == RunCompletionInfo(runId: testRunId, durationMs: 1234))
    #expect(store.text == "")
    #expect(store.thinking == "")
    #expect(store.hasThinking == false)
    #expect(store.toolCalls.isEmpty)
    #expect(store.fullThinkingText == "")
  }

  @Test("run_cancelled settles without recording a completion duration")
  func runCancelledSettle() {
    let store = SessionStreamStore()
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))
    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: "partial")))

    let applied = store.apply(makeEvent(seq: seq, payload: .runCancelled))

    #expect(applied.onRunSettled == true)
    #expect(store.isRunning == false)
    #expect(store.lastCompletion == nil)
    #expect(store.hasLiveContent == true)
    #expect(store.text == "partial")
  }

  @Test("run_failed settles and clears live content immediately")
  func runFailedClearsLiveContent() {
    let store = SessionStreamStore()
    defer { store.dispose() }
    let seq = SeqGenerator()

    _ = store.apply(makeEvent(seq: seq, payload: .runStarted(model: "model-x")))
    _ = store.apply(makeEvent(seq: seq, payload: .thinkingDelta(delta: "hmm")))
    _ = store.apply(makeEvent(seq: seq, payload: .textDelta(delta: "partial answer")))
    #expect(store.text == "partial answer")

    let applied = store.apply(
      makeEvent(seq: seq, payload: .runFailed(error: "provider exploded"))
    )

    #expect(applied.onRunSettled == true)
    #expect(store.isRunning == false)
    #expect(store.activeRunId == nil)
    #expect(store.error == "provider exploded")
    #expect(store.hasLiveContent == false)
    #expect(store.text == "")
    #expect(store.thinking == "")
    #expect(store.hasThinking == false)
    #expect(store.toolCalls.isEmpty)
    #expect(store.fullThinkingText == "")
    #expect(store.lastCompletion == nil)
  }

  @Test("syncFromActiveRun, setConnected, setError, and reset manage lifecycle cleanly")
  func lifecycleHelpers() throws {
    let store = SessionStreamStore()
    defer { store.dispose() }

    let activeRun = try decodeRunRecord(
      """
      {
        "id": "run_active",
        "session_id": "ses_test",
        "status": "running",
        "started_at": "2026-01-01T00:00:00Z",
        "finished_at": null,
        "error": null,
        "last_seq": 5,
        "model_used": "gpt-5",
        "usage": null
      }
      """
    )

    store.syncFromActiveRun(activeRun)
    #expect(store.isRunning == true)
    #expect(store.activeRunId == "run_active")
    #expect(store.activeModel == "gpt-5")
    #expect(store.runStartedAt == "2026-01-01T00:00:00Z")
    #expect(store.hasLiveContent == true)

    store.setConnected(true)
    #expect(store.connected == true)

    store.setError("temporary glitch")
    #expect(store.error == "temporary glitch")

    store.syncFromActiveRun(nil)
    #expect(store.isRunning == false)
    #expect(store.activeRunId == nil)
    #expect(store.hasLiveContent == false)

    store.reset()
    #expect(store.connected == false)
    #expect(store.isRunning == false)
    #expect(store.error == nil)
    #expect(store.lastCompletion == nil)
  }
}

// MARK: - SSEParser Tests

@Suite("SSEParser")
struct SSEParserTests {

  @Test("parses frames across split byte chunks including multi-byte UTF-8")
  func splitChunksAndUTF8() {
    var parser = SSEParser()
    let raw = "id: 1\nevent: message\ndata: hello 🚀 world\n\n"
    let bytes = Array(raw.utf8)

    var collected: [SSEFrame] = []
    // Feed 3 bytes at a time so the 4-byte emoji 🚀 is split across chunk boundaries.
    var index = 0
    while index < bytes.count {
      let end = min(index + 3, bytes.count)
      collected.append(contentsOf: parser.feed(Data(bytes[index..<end])))
      index = end
    }

    #expect(collected.count == 1)
    #expect(collected[0] == SSEFrame(id: "1", event: "message", data: "hello 🚀 world"))
    #expect(parser.lastEventId == "1")
  }

  @Test("handles CRLF, LF, and CR line endings including split CRLF")
  func lineEndings() {
    var parser = SSEParser()

    var frames: [SSEFrame] = []
    frames.append(contentsOf: parser.feed("data: crlf-1\r"))
    frames.append(contentsOf: parser.feed("\n\r"))
    frames.append(contentsOf: parser.feed("\ndata: cr-only\r\rdata: lf-only\n\n"))

    #expect(frames.count == 3)
    #expect(frames[0].data == "crlf-1")
    #expect(frames[1].data == "cr-only")
    #expect(frames[2].data == "lf-only")
  }

  @Test("joins multi-line data fields and strips at most one leading space")
  func multiLineData() {
    var parser = SSEParser()
    let payload = "data: line 1\ndata:  indented\ndata:\ndata: line 4\n\n"
    let frames = parser.feed(payload)

    #expect(frames.count == 1)
    #expect(frames[0].data == "line 1\n indented\n\nline 4")
  }

  @Test("ignores comment lines and empty event frames")
  func commentsAndHeartbeats() {
    var parser = SSEParser()
    let frames = parser.feed(": keep-alive\n\n: another comment\nevent: ping\n\n")
    #expect(frames.isEmpty)
  }

  @Test("flush emits pending frame at EOF")
  func flushAtEOF() {
    var parser = SSEParser()
    let duringFeed = parser.feed("event: partial\ndata: hello")
    #expect(duringFeed.isEmpty)

    let flushed = parser.flush()
    #expect(flushed == SSEFrame(event: "partial", data: "hello"))
    #expect(parser.flush() == nil)
  }

  @Test("decodeSessionEvent parses valid JSON events and returns nil for invalid payloads")
  func decodeEventHelper() {
    let validJson = """
      {"seq":7,"run_id":"run_9","session_id":"ses_1","timestamp":"2026-01-01T00:00:00Z","type":"text_delta","delta":"Hi"}
      """
    let decoded = decodeSessionEvent(from: validJson)
    #expect(
      decoded
        == SessionEvent(
          seq: 7,
          runId: "run_9",
          sessionId: "ses_1",
          timestamp: "2026-01-01T00:00:00Z",
          payload: .textDelta(delta: "Hi")
        )
    )

    #expect(decodeSessionEvent(from: "") == nil)
    #expect(decodeSessionEvent(from: "not json") == nil)
  }
}
