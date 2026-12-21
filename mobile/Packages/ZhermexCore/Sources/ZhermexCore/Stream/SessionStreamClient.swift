import Foundation

/// Configuration for `SessionStreamClient`, keeping the SSE client decoupled from storage/UI layers.
public struct SessionStreamConfig: Sendable {
  public let baseUrl: String
  public let token: String?
  public let profileSlug: String?
  public let initialAfterSeq: Int
  public let onSeqAdvanced: @Sendable (Int) -> Void
  public let onUnauthorized: @Sendable () -> Void
  public let onApplyResult: @MainActor @Sendable (SessionEventApplyResult) -> Void
  public let onEvent: @MainActor @Sendable (SessionEvent) -> Void
  public let urlSession: URLSession

  public init(
    baseUrl: String,
    token: String? = nil,
    profileSlug: String? = nil,
    initialAfterSeq: Int = 0,
    onSeqAdvanced: @escaping @Sendable (Int) -> Void = { _ in },
    onUnauthorized: @escaping @Sendable () -> Void = {},
    onApplyResult: @escaping @MainActor @Sendable (SessionEventApplyResult) -> Void = { _ in },
    onEvent: @escaping @MainActor @Sendable (SessionEvent) -> Void = { _ in },
    urlSession: URLSession = .shared
  ) {
    self.baseUrl = baseUrl
    self.token = token
    self.profileSlug = profileSlug
    self.initialAfterSeq = initialAfterSeq
    self.onSeqAdvanced = onSeqAdvanced
    self.onUnauthorized = onUnauthorized
    self.onApplyResult = onApplyResult
    self.onEvent = onEvent
    self.urlSession = urlSession
  }
}

/// Manages a resilient SSE connection to `/api/v1/sessions/{sessionId}/stream` with
/// sequence deduplication, exponential backoff reconnection, and foreground resume.
@MainActor
public final class SessionStreamClient {
  public private(set) var cursorSeq: Int

  private let sessionId: String
  private let store: SessionStreamStore
  private let config: SessionStreamConfig

  private var trackedRunId: String?
  private var streamTask: Task<Void, Never>?
  private var seqFlushTask: Task<Void, Never>?
  private var pendingSeq: Int?
  private var stopRetrying = false
  private var isDisconnected = false
  private var attemptOpened = false

  public init(sessionId: String, store: SessionStreamStore, config: SessionStreamConfig) {
    self.sessionId = sessionId
    self.store = store
    self.config = config
    self.cursorSeq = config.initialAfterSeq
    self.trackedRunId = store.activeRunId
  }

  /// Start streaming events from `cursorSeq`. Cancels any existing connection task first.
  public func connect() {
    streamTask?.cancel()
    streamTask = nil
    stopRetrying = false
    isDisconnected = false
    startLoop()
  }

  /// Immediately drop any active or backing-off connection and reconnect from `cursorSeq`
  /// (e.g. on foreground resume when `scenePhase == .active`).
  public func reconnectNow() {
    guard !stopRetrying else { return }
    streamTask?.cancel()
    streamTask = nil
    isDisconnected = false
    startLoop()
  }

  /// Disconnect cleanly and cancel all background tasks.
  public func disconnect() {
    isDisconnected = true
    streamTask?.cancel()
    streamTask = nil
    flushPendingSeq()
    store.setConnected(false)
  }

  /// Advance the replay cursor monotonically when a detail refetch observes a higher sequence.
  public func updateCursor(afterSeq: Int) {
    if afterSeq > cursorSeq {
      cursorSeq = afterSeq
    }
  }

  /// Update the tracked run ID (e.g. after optimistically seeding a newly submitted run).
  public func setTrackedRunId(_ runId: String?) {
    trackedRunId = runId
  }

  // MARK: - Connection Loop

  private func startLoop() {
    streamTask = Task { [weak self] in
      var retrySeconds: Double = 1.0

      while !Task.isCancelled {
        guard let self, !self.isDisconnected, !self.stopRetrying else { break }
        guard let request = self.buildRequest() else {
          self.store.setConnected(false)
          self.store.setError("Invalid stream URL.")
          self.stopRetrying = true
          break
        }

        self.attemptOpened = false
        do {
          try await Self.consumeStream(
            session: self.config.urlSession,
            request: request,
            onOpen: { [weak self] in
              guard let self, !self.isDisconnected else { return }
              self.attemptOpened = true
              self.store.setConnected(true)
              self.store.setError(nil)
            },
            onEvent: { [weak self] event in
              self?.handleIncomingEvent(event)
            },
            onHttpFailure: { [weak self] statusCode in
              self?.handleHttpFailure(statusCode)
            }
          )
        } catch is CancellationError {
          break
        } catch {
          // Transient error: fall through to exponential backoff reconnection.
        }

        guard !Task.isCancelled, !self.isDisconnected, !self.stopRetrying else {
          break
        }

        if self.attemptOpened {
          retrySeconds = 1.0
        }
        self.store.setConnected(false)
        self.flushPendingSeq()

        do {
          try await Task.sleep(for: .seconds(retrySeconds))
        } catch {
          break
        }
        retrySeconds = min(retrySeconds * 2.0, 15.0)
      }
    }
  }

  private func buildRequest() -> URLRequest? {
    let trimmedBase = config.baseUrl
      .trimmingCharacters(in: .whitespacesAndNewlines)
      .replacingOccurrences(of: "/+$", with: "", options: .regularExpression)

    let segmentAllowed = CharacterSet.urlPathAllowed.subtracting(CharacterSet(charactersIn: "/"))
    guard !trimmedBase.isEmpty,
      let encodedSessionId = sessionId.addingPercentEncoding(withAllowedCharacters: segmentAllowed),
      let url = URL(
        string: "\(trimmedBase)/api/v1/sessions/\(encodedSessionId)/stream?after_seq=\(cursorSeq)"
      )
    else {
      return nil
    }

    var request = URLRequest(url: url)
    request.httpMethod = "GET"
    request.timeoutInterval = 120
    request.setValue("text/event-stream", forHTTPHeaderField: "Accept")
    request.setValue("no-cache", forHTTPHeaderField: "Cache-Control")
    if let token = config.token, !token.isEmpty {
      request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
    }
    if let profileSlug = config.profileSlug, !profileSlug.isEmpty {
      request.setValue(profileSlug, forHTTPHeaderField: "X-Zhermex-Profile")
    }
    return request
  }

  private func handleHttpFailure(_ statusCode: Int) {
    store.setConnected(false)
    switch statusCode {
    case 401, 403:
      stopRetrying = true
      store.setError("Session authorization failed. Please sign in again.")
      config.onUnauthorized()
    case 404:
      stopRetrying = true
      store.setError("Session not found.")
    default:
      break
    }
  }

  private func handleIncomingEvent(_ event: SessionEvent) {
    guard event.seq > cursorSeq else { return }
    cursorSeq = event.seq
    queueSeqPersist(event.seq)

    if let trackedRunId, event.runId != trackedRunId {
      switch event.payload {
      case .runStarted, .sessionUpdated, .sessionDeleted:
        break
      default:
        return
      }
    }

    let applied = store.apply(event)
    switch event.payload {
    case .runStarted:
      trackedRunId = event.runId
    case .runCompleted, .runCancelled, .runFailed:
      trackedRunId = nil
      flushPendingSeq()
    default:
      break
    }

    if applied.hasEffects {
      config.onApplyResult(applied)
    }
    config.onEvent(event)
  }

  private func queueSeqPersist(_ seq: Int) {
    pendingSeq = seq
    guard seqFlushTask == nil else { return }
    seqFlushTask = Task { [weak self] in
      try? await Task.sleep(for: .seconds(1))
      guard !Task.isCancelled else { return }
      self?.flushPendingSeq()
    }
  }

  private func flushPendingSeq() {
    seqFlushTask?.cancel()
    seqFlushTask = nil
    if let seq = pendingSeq {
      pendingSeq = nil
      config.onSeqAdvanced(seq)
    }
  }

  // MARK: - Off-MainActor Byte Streaming

  private struct StreamHTTPStatusError: Error {
    let statusCode: Int
  }

  private nonisolated static func consumeStream(
    session: URLSession,
    request: URLRequest,
    onOpen: @MainActor @Sendable () -> Void,
    onEvent: @MainActor @Sendable (SessionEvent) -> Void,
    onHttpFailure: @MainActor @Sendable (Int) -> Void
  ) async throws {
    let (bytes, response) = try await session.bytes(for: request)

    if let http = response as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
      await onHttpFailure(http.statusCode)
      throw StreamHTTPStatusError(statusCode: http.statusCode)
    }

    await onOpen()

    var parser = SSEParser()
    var chunk: [UInt8] = []
    chunk.reserveCapacity(4096)

    for try await byte in bytes {
      try Task.checkCancellation()
      chunk.append(byte)
      if byte == 0x0A || byte == 0x0D || chunk.count >= 4096 {
        let frames = parser.feed(Data(chunk))
        chunk.removeAll(keepingCapacity: true)
        for frame in frames {
          if let event = decodeSessionEvent(from: frame.data) {
            await onEvent(event)
          }
        }
      }
    }

    if !chunk.isEmpty {
      for frame in parser.feed(Data(chunk)) {
        if let event = decodeSessionEvent(from: frame.data) {
          await onEvent(event)
        }
      }
    }

    if let trailing = parser.flush(), let event = decodeSessionEvent(from: trailing.data) {
      await onEvent(event)
    }
  }
}
