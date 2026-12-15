import Foundation
import Observation

/// Side-effect signals produced when applying a `SessionEvent` to `SessionStreamStore`.
public struct SessionEventApplyResult: Sendable, Equatable {
  public struct SessionUpdate: Sendable, Equatable {
    public let targetSessionId: String
    public let title: String?
    public let archived: Bool?
    public let modelOverride: String?
    public let hasModelOverride: Bool

    public init(
      targetSessionId: String,
      title: String?,
      archived: Bool?,
      modelOverride: String?,
      hasModelOverride: Bool
    ) {
      self.targetSessionId = targetSessionId
      self.title = title
      self.archived = archived
      self.modelOverride = modelOverride
      self.hasModelOverride = hasModelOverride
    }
  }

  public var onMessageCommitted: Bool
  public var onQueueChanged: Bool
  public var onRunSettled: Bool
  public var sessionUpdated: SessionUpdate?
  public var sessionDeleted: String?

  public var hasEffects: Bool {
    onMessageCommitted
      || onQueueChanged
      || onRunSettled
      || sessionUpdated != nil
      || sessionDeleted != nil
  }

  public init(
    onMessageCommitted: Bool = false,
    onQueueChanged: Bool = false,
    onRunSettled: Bool = false,
    sessionUpdated: SessionUpdate? = nil,
    sessionDeleted: String? = nil
  ) {
    self.onMessageCommitted = onMessageCommitted
    self.onQueueChanged = onQueueChanged
    self.onRunSettled = onRunSettled
    self.sessionUpdated = sessionUpdated
    self.sessionDeleted = sessionDeleted
  }
}

/// Observable store for a single session's live SSE stream.
///
/// Token/thinking/tool deltas are buffered in `@ObservationIgnored` raw storage and
/// flushed via a leading+trailing throttle (`deltaFlushIntervalMs`, default 100 ms,
/// or eagerly above `maxPendingChars`). Collapsed thinking and collapsed tool output
/// accumulate silently in raw memory without mutating any observable property until
/// expanded or finished.
@Observable
@MainActor
public final class SessionStreamStore {
  public static let defaultDeltaFlushIntervalMs = 100
  public static let maxPendingChars = 64_000

  // MARK: - Observable Meta State

  public private(set) var connected = false
  public private(set) var isRunning = false
  public private(set) var activeRunId: String?
  public private(set) var activeModel: String?
  public private(set) var hasLiveContent = false
  public private(set) var error: String?
  public private(set) var runStartedAt: String?
  public private(set) var lastCompletion: RunCompletionInfo?

  // MARK: - Observable Live State

  public private(set) var hasThinking = false
  public private(set) var thinkingDone = false
  public private(set) var thinkingChars = 0
  public private(set) var thinking = ""
  public private(set) var thinkingExpanded = false
  public private(set) var text = ""
  public private(set) var toolCalls: [LiveToolCall] = []
  public private(set) var pendingSecrets: [PendingSecretRequest] = []

  // MARK: - Raw Turn Buffers (Observation-Ignored)

  @ObservationIgnored private let deltaFlushIntervalMs: Int
  @ObservationIgnored private var rawThinking = ""
  @ObservationIgnored private var rawText = ""
  @ObservationIgnored private var toolOrder: [String] = []
  @ObservationIgnored private var toolMap: [String: LiveToolCall] = [:]
  @ObservationIgnored private var rawToolOutputs: [String: String] = [:]
  @ObservationIgnored private var hasThinkingState = false
  @ObservationIgnored private var thinkingDoneState = false
  @ObservationIgnored private var expandedTools: Set<String> = []
  /// Frozen after `message_committed` (assistant) until acknowledged or next turn.
  @ObservationIgnored private var lastCommittedAssistantId: String?

  // MARK: - Coalesced Delta Buffers (Observation-Ignored)

  @ObservationIgnored private var pendingThinking = ""
  @ObservationIgnored private var pendingText = ""
  @ObservationIgnored private var pendingToolOutput: [String: String] = [:]
  @ObservationIgnored private var pendingRunId: String?
  @ObservationIgnored private var flushTask: Task<Void, Never>?
  @ObservationIgnored private var lastFlushInstant: ContinuousClock.Instant?

  public init(deltaFlushIntervalMs: Int = SessionStreamStore.defaultDeltaFlushIntervalMs) {
    self.deltaFlushIntervalMs = max(0, deltaFlushIntervalMs)
  }

  /// Full raw thinking buffer, even while collapsed (observable `thinking` stays empty).
  public var fullThinkingText: String {
    rawThinking
  }

  /// Full raw output accumulated for a tool call, even while collapsed.
  public func toolOutput(for toolId: String) -> String {
    rawToolOutputs[toolId] ?? ""
  }

  /// Current `LiveToolCall` snapshot for a specific tool ID.
  /// Reads the observable `toolCalls` array so SwiftUI views track live updates.
  public func tool(for toolId: String) -> LiveToolCall? {
    toolCalls.first { $0.id == toolId }
  }

  public func isToolExpanded(_ toolId: String) -> Bool {
    expandedTools.contains(toolId)
  }

  // MARK: - Controls

  /// Reveal or hide the live thinking text in observable state.
  public func setThinkingExpanded(_ expanded: Bool) {
    let changed = thinkingExpanded != expanded
    var revealed = false
    if !pendingThinking.isEmpty {
      rawThinking += pendingThinking
      pendingThinking = ""
      revealed = true
    }
    setIfChanged(\.thinkingExpanded, expanded)
    if changed || revealed {
      syncLiveState()
    }
  }

  /// Reveal or hide a tool call's streaming output.
  public func setToolExpanded(_ toolId: String, expanded: Bool) {
    let was = expandedTools.contains(toolId)
    if expanded {
      expandedTools.insert(toolId)
    } else {
      expandedTools.remove(toolId)
    }
    guard expanded != was else { return }

    if expanded {
      if let pending = pendingToolOutput.removeValue(forKey: toolId), !pending.isEmpty {
        rawToolOutputs[toolId, default: ""] += pending
      }
      if var tool = toolMap[toolId] {
        let raw = rawToolOutputs[toolId] ?? ""
        if tool.output != raw {
          tool.output = raw
          toolMap[toolId] = tool
          syncToolCalls()
        }
      }
    }
  }

  /// Mark a freshly sent run as active without waiting for SSE `run_started`.
  public func seedActiveRun(_ runId: String, startedAt: String? = nil) {
    setIfChanged(\.isRunning, true)
    setIfChanged(\.activeRunId, runId)
    setIfChanged(\.runStartedAt, startedAt)
    setIfChanged(\.hasLiveContent, true)
  }

  public func setConnected(_ connected: Bool) {
    setIfChanged(\.connected, connected)
  }

  public func setError(_ error: String?) {
    setIfChanged(\.error, error)
  }

  public func syncPendingSecrets(_ requests: [PendingSecretRequest]) {
    guard isRunning else {
      setIfChanged(\.pendingSecrets, [])
      return
    }
    setIfChanged(\.pendingSecrets, requests)
  }

  public func markSecretResolved(_ requestId: String) {
    let filtered = pendingSecrets.filter { $0.requestId != requestId }
    setIfChanged(\.pendingSecrets, filtered)
  }

  /// Clear turn buffers frozen by the last assistant `message_committed` once rendered.
  public func acknowledgeCommittedMessages(_ messageIds: Set<String>) {
    guard let committed = lastCommittedAssistantId, messageIds.contains(committed) else {
      return
    }
    lastCommittedAssistantId = nil
    rawThinking = ""
    rawText = ""
    pendingThinking = ""
    hasThinkingState = false
    thinkingDoneState = false
    syncLiveState()
  }

  /// Drop frozen live content after a settled run's refresh has landed.
  public func clearSettledLive() {
    guard !isRunning else { return }
    rawThinking = ""
    rawText = ""
    toolOrder = []
    toolMap.removeAll()
    rawToolOutputs.removeAll()
    pendingThinking = ""
    pendingText = ""
    pendingToolOutput.removeAll()
    cancelFlushTimer()
    lastCommittedAssistantId = nil
    hasThinkingState = false
    thinkingDoneState = false
    setIfChanged(\.hasLiveContent, false)
    syncLiveState()
  }

  /// Synchronize store meta/live state against a `SessionDetailResponse.activeRun`.
  public func syncFromActiveRun(_ run: RunRecord?) {
    if let run, run.finishedAt == nil {
      if activeRunId != run.id {
        setIfChanged(\.isRunning, true)
        setIfChanged(\.activeRunId, run.id)
        setIfChanged(\.runStartedAt, run.startedAt)
        if let model = run.modelUsed {
          setIfChanged(\.activeModel, model)
        }
        setIfChanged(\.hasLiveContent, true)
        setIfChanged(\.error, nil)
      } else {
        setIfChanged(\.isRunning, true)
        if runStartedAt == nil {
          setIfChanged(\.runStartedAt, run.startedAt)
        }
        if activeModel == nil, let model = run.modelUsed {
          setIfChanged(\.activeModel, model)
        }
        setIfChanged(\.hasLiveContent, true)
      }
    } else {
      setIfChanged(\.isRunning, false)
      setIfChanged(\.activeRunId, nil)
      setIfChanged(\.runStartedAt, nil)
      setIfChanged(\.pendingSecrets, [])
      if let run, run.status == "completed", let durationMs = run.durationMs {
        setIfChanged(\.lastCompletion, RunCompletionInfo(runId: run.id, durationMs: durationMs))
      }
      if let run, run.status == "failed", let err = run.error {
        setIfChanged(\.error, err)
      }
      clearSettledLive()
    }
  }

  /// Reset the entire store (session or profile switch).
  public func reset(
    activeRunId: String? = nil,
    runStartedAt: String? = nil,
    keepLastCompletion: Bool = false
  ) {
    resetTurn()
    setIfChanged(\.thinkingExpanded, false)
    expandedTools.removeAll()
    setIfChanged(\.connected, false)
    setIfChanged(\.isRunning, activeRunId != nil)
    setIfChanged(\.activeRunId, activeRunId)
    setIfChanged(\.pendingSecrets, [])
    setIfChanged(\.activeModel, nil)
    setIfChanged(\.hasLiveContent, activeRunId != nil)
    setIfChanged(\.error, nil)
    setIfChanged(\.runStartedAt, activeRunId != nil ? runStartedAt : nil)
    if !keepLastCompletion {
      setIfChanged(\.lastCompletion, nil)
    }
    lastFlushInstant = nil
    syncLiveState()
  }

  /// Flush any pending coalesced deltas immediately.
  public func flushNow() {
    flushPending()
  }

  /// Cancel any scheduled coalescing task.
  public func dispose() {
    cancelFlushTimer()
  }

  // MARK: - Event Application

  /// Apply one decoded `SessionEvent` and return side-effect flags for the caller.
  public func apply(_ event: SessionEvent) -> SessionEventApplyResult {
    var result = SessionEventApplyResult()

    switch event.payload {
    case .runStarted(let model):
      flushPending()
      resetTurn()
      setIfChanged(\.thinkingExpanded, false)
      expandedTools.removeAll()
      setIfChanged(\.connected, true)
      setIfChanged(\.isRunning, true)
      setIfChanged(\.activeRunId, event.runId)
      setIfChanged(\.activeModel, model)
      setIfChanged(\.pendingSecrets, [])
      setIfChanged(\.error, nil)
      setIfChanged(\.runStartedAt, event.timestamp)
      setIfChanged(\.hasLiveContent, true)
      syncLiveState()

    case .thinkingDelta(let delta):
      if lastCommittedAssistantId != nil {
        resetTurn()
      }
      if !thinkingExpanded {
        rawThinking += delta
        if !hasThinkingState {
          // First thinking token of the turn: one meta/live transition only.
          hasThinkingState = true
          setIfChanged(\.isRunning, true)
          setIfChanged(\.activeRunId, event.runId)
          setIfChanged(\.hasLiveContent, true)
          syncLiveState()
        }
        // Subsequent collapsed deltas accumulate in raw memory only.
        break
      }

      if !hasThinkingState {
        hasThinkingState = true
        setIfChanged(\.isRunning, true)
        setIfChanged(\.activeRunId, event.runId)
        setIfChanged(\.hasLiveContent, true)
      }
      pendingThinking += delta
      pendingRunId = event.runId
      let flushed = scheduleFlush()
      if !flushed {
        syncLiveState()
      }

    case .textDelta(let delta):
      let fresh = lastCommittedAssistantId != nil
      if fresh {
        resetTurn()
      }
      var transitioned = false
      if hasThinkingState && !thinkingDoneState {
        thinkingDoneState = true
        transitioned = true
      }
      pendingText += delta
      pendingRunId = event.runId
      let flushed = scheduleFlush()
      if (transitioned || fresh) && !flushed {
        syncLiveState()
      }

    case .toolStarted(let toolCallId, let name, let arguments):
      flushPending()
      if lastCommittedAssistantId != nil {
        resetTurn()
      }
      if hasThinkingState && !thinkingDoneState {
        thinkingDoneState = true
      }
      if !isRunning || activeRunId != event.runId || !hasLiveContent {
        setIfChanged(\.isRunning, true)
        setIfChanged(\.activeRunId, event.runId)
        setIfChanged(\.hasLiveContent, true)
      }
      toolMap[toolCallId] = LiveToolCall(
        id: toolCallId,
        name: name,
        arguments: arguments,
        output: "",
        status: .running
      )
      toolOrder.removeAll { $0 == toolCallId }
      toolOrder.append(toolCallId)
      rawToolOutputs[toolCallId] = ""
      pendingToolOutput.removeValue(forKey: toolCallId)
      syncLiveState()

    case .toolOutput(let toolCallId, let chunk):
      if !expandedTools.contains(toolCallId) {
        // Collapsed: accumulate in raw memory only (no timer, no observable writes).
        rawToolOutputs[toolCallId, default: ""] += chunk
        break
      }
      pendingToolOutput[toolCallId, default: ""] += chunk
      _ = scheduleFlush()

    case .toolFinished(let toolCallId, let content, let isError):
      flushPending()
      if var tool = toolMap[toolCallId] {
        tool.output = content
        tool.status = isError ? .error : .done
        toolMap[toolCallId] = tool
      }
      rawToolOutputs[toolCallId] = content
      pendingToolOutput.removeValue(forKey: toolCallId)
      syncLiveState()

    case .messageCommitted(let messageId, let role):
      flushPending()
      if role == .assistant {
        lastCommittedAssistantId = messageId
        if hasThinkingState && !thinkingDoneState {
          thinkingDoneState = true
          syncLiveState()
        }
      }
      result.onMessageCommitted = true

    case .contextCompacted:
      result.onMessageCommitted = true

    case .runSteered:
      break

    case .messageQueued, .messageDequeued, .queueDrained:
      result.onQueueChanged = true

    case .sessionUpdated(
      let targetSessionId,
      let title,
      let archived,
      let modelOverride,
      let hasModelOverride
    ):
      result.sessionUpdated = SessionEventApplyResult.SessionUpdate(
        targetSessionId: targetSessionId,
        title: title,
        archived: archived,
        modelOverride: modelOverride,
        hasModelOverride: hasModelOverride
      )

    case .sessionDeleted(let targetSessionId):
      result.sessionDeleted = targetSessionId

    case .secretRequested(let requestId, let label, let description, let name):
      flushPending()
      setIfChanged(\.isRunning, true)
      setIfChanged(\.activeRunId, event.runId)
      setIfChanged(\.hasLiveContent, true)
      var next = pendingSecrets.filter { $0.requestId != requestId }
      next.append(
        PendingSecretRequest(
          requestId: requestId,
          label: label,
          description: description,
          name: name,
          createdAt: event.timestamp
        )
      )
      setIfChanged(\.pendingSecrets, next)

    case .secretResolved(let requestId, _, _):
      flushPending()
      markSecretResolved(requestId)

    case .runCompleted(_, let durationMs):
      flushPending()
      setIfChanged(\.isRunning, false)
      setIfChanged(\.activeRunId, nil)
      setIfChanged(\.runStartedAt, nil)
      setIfChanged(\.pendingSecrets, [])
      setIfChanged(\.error, nil)
      if hasThinkingState && !thinkingDoneState {
        thinkingDoneState = true
      }
      if let durationMs {
        setIfChanged(\.lastCompletion, RunCompletionInfo(runId: event.runId, durationMs: durationMs))
      }
      // Keep thinking/text/toolCalls frozen until clearSettledLive() runs after refetch.
      syncLiveState()
      result.onRunSettled = true

    case .runCancelled:
      flushPending()
      setIfChanged(\.isRunning, false)
      setIfChanged(\.activeRunId, nil)
      setIfChanged(\.runStartedAt, nil)
      setIfChanged(\.pendingSecrets, [])
      setIfChanged(\.error, nil)
      if hasThinkingState && !thinkingDoneState {
        thinkingDoneState = true
      }
      syncLiveState()
      result.onRunSettled = true

    case .runFailed(let err):
      flushPending()
      resetTurn()
      setIfChanged(\.thinkingExpanded, false)
      expandedTools.removeAll()
      setIfChanged(\.isRunning, false)
      setIfChanged(\.activeRunId, nil)
      setIfChanged(\.runStartedAt, nil)
      setIfChanged(\.pendingSecrets, [])
      setIfChanged(\.error, err)
      setIfChanged(\.hasLiveContent, false)
      syncLiveState()
      result.onRunSettled = true

    case .unknown:
      break
    }

    return result
  }

  // MARK: - Internals

  private func syncLiveState() {
    setIfChanged(\.hasThinking, hasThinkingState)
    setIfChanged(\.thinkingDone, thinkingDoneState)
    let nextChars = (thinkingExpanded || thinkingDoneState) ? rawThinking.count : 0
    setIfChanged(\.thinkingChars, nextChars)
    let nextThinking = thinkingExpanded ? rawThinking : ""
    setIfChanged(\.thinking, nextThinking)
    setIfChanged(\.text, rawText)
    syncToolCalls()
  }

  private func syncToolCalls() {
    let nextTools = toolOrder.compactMap { toolMap[$0] }
    setIfChanged(\.toolCalls, nextTools)
  }

  private func setIfChanged<Value: Equatable>(
    _ keyPath: ReferenceWritableKeyPath<SessionStreamStore, Value>,
    _ next: Value
  ) {
    if self[keyPath: keyPath] != next {
      self[keyPath: keyPath] = next
    }
  }

  private func cancelFlushTimer() {
    flushTask?.cancel()
    flushTask = nil
  }

  private func totalPendingChars() -> Int {
    var total = pendingThinking.count + pendingText.count
    for chunk in pendingToolOutput.values {
      total += chunk.count
    }
    return total
  }

  /// Leading + trailing throttle. Returns `true` when flushed synchronously.
  private func scheduleFlush() -> Bool {
    if totalPendingChars() >= Self.maxPendingChars || deltaFlushIntervalMs == 0 {
      flushPending()
      return true
    }

    let now = ContinuousClock.now
    let interval = Duration.milliseconds(deltaFlushIntervalMs)

    if flushTask == nil {
      if let lastFlushInstant {
        let elapsed = lastFlushInstant.duration(to: now)
        if elapsed >= interval {
          flushPending()
          return true
        }
        let remaining = interval - elapsed
        let delay = remaining > .milliseconds(1) ? remaining : .milliseconds(1)
        flushTask = Task { [weak self] in
          try? await Task.sleep(for: delay)
          guard !Task.isCancelled else { return }
          self?.flushTask = nil
          self?.flushPending()
        }
      } else {
        flushPending()
        return true
      }
    }

    return false
  }

  private func flushPending() {
    cancelFlushTimer()
    let thinkingChunk = pendingThinking
    let textChunk = pendingText
    let toolOutputChunks = pendingToolOutput
    let runId = pendingRunId

    pendingThinking = ""
    pendingText = ""
    pendingToolOutput.removeAll()
    pendingRunId = nil

    let appliedAny = !thinkingChunk.isEmpty || !textChunk.isEmpty || !toolOutputChunks.isEmpty
    if appliedAny {
      lastFlushInstant = .now
    }

    if let runId, !isRunning || runId != activeRunId || !hasLiveContent {
      setIfChanged(\.isRunning, true)
      setIfChanged(\.activeRunId, runId)
      setIfChanged(\.hasLiveContent, true)
    }

    var liveChanged = false
    if !thinkingChunk.isEmpty {
      rawThinking += thinkingChunk
      liveChanged = true
    }
    if !textChunk.isEmpty {
      rawText += textChunk
      liveChanged = true
    }
    for (toolId, chunk) in toolOutputChunks {
      let raw = (rawToolOutputs[toolId] ?? "") + chunk
      rawToolOutputs[toolId] = raw
      if var tool = toolMap[toolId], expandedTools.contains(toolId) {
        tool.output = raw
        toolMap[toolId] = tool
        liveChanged = true
      }
    }

    if liveChanged {
      syncLiveState()
    }
  }

  /// Drop the current turn's content buffers while preserving expansion flags.
  private func resetTurn() {
    rawThinking = ""
    rawText = ""
    toolOrder.removeAll()
    toolMap.removeAll()
    rawToolOutputs.removeAll()
    hasThinkingState = false
    thinkingDoneState = false
    lastCommittedAssistantId = nil
    pendingThinking = ""
    pendingText = ""
    pendingToolOutput.removeAll()
    pendingRunId = nil
    cancelFlushTimer()
  }
}
