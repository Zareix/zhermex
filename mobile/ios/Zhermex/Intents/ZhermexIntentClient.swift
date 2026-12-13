import Foundation

nonisolated struct ZhermexProfileDTO: Decodable, Sendable {
  let id: String
  let slug: String
  let displayName: String

  enum CodingKeys: String, CodingKey {
    case id
    case slug
    case displayName = "display_name"
  }
}

nonisolated struct ZhermexSessionDTO: Decodable, Sendable {
  let id: String
  let title: String
  let source: String
  let modelOverride: String?
  let updatedAt: String

  enum CodingKeys: String, CodingKey {
    case id
    case title
    case source
    case modelOverride = "model_override"
    case updatedAt = "updated_at"
  }
}

nonisolated struct ZhermexSessionSearchDTO: Decodable, Sendable {
  let sessionId: String
  let sessionTitle: String
  let snippet: String

  enum CodingKeys: String, CodingKey {
    case sessionId = "session_id"
    case sessionTitle = "session_title"
    case snippet
  }
}

nonisolated struct ZhermexAskResult: Sendable {
  let sessionId: String
  let sessionTitle: String
  let reply: String
}

private nonisolated struct CreateSessionBody: Encodable {
  let title: String?
  let modelOverride: String?

  enum CodingKeys: String, CodingKey {
    case title
    case modelOverride = "model_override"
  }
}

private nonisolated struct UpdateSessionModelBody: Encodable {
  let modelOverride: String

  enum CodingKeys: String, CodingKey {
    case modelOverride = "model_override"
  }
}

private nonisolated struct SendMessageBody: Encodable {
  let content: String
}

private nonisolated struct SendMessageResponseDTO: Decodable {
  let runId: String
  let messageId: String

  enum CodingKeys: String, CodingKey {
    case runId = "run_id"
    case messageId = "message_id"
  }
}

private nonisolated struct SessionDetailDTO: Decodable {
  let session: ZhermexSessionDTO
  let messages: [MessageDTO]
  let latestSeq: Int

  enum CodingKeys: String, CodingKey {
    case session
    case messages
    case latestSeq = "latest_seq"
  }
}

private nonisolated struct MessageDTO: Decodable {
  let id: String
  let runId: String?
  let role: String
  let parts: [ContentPartDTO]

  enum CodingKeys: String, CodingKey {
    case id
    case runId = "run_id"
    case role
    case parts
  }
}

private nonisolated struct ContentPartDTO: Decodable {
  let type: String
  let text: String?
}

private nonisolated struct StreamEventEnvelope: Decodable {
  let seq: Int
  let runId: String
  let type: String
  let delta: String?
  let role: String?
  let error: String?

  enum CodingKeys: String, CodingKey {
    case seq
    case runId = "run_id"
    case type
    case delta
    case role
    case error
  }
}

private nonisolated struct ServerErrorEnvelope: Decodable {
  let error: String
}

nonisolated struct ZhermexIntentClient: Sendable {
  let config: ZhermexIntentConfig

  init() throws {
    self.config = try ZhermexIntentConfig.load()
  }

  func listProfiles() async throws -> [ZhermexProfileDTO] {
    return try await sendJSON(path: "/profiles", method: "GET", profileSlug: nil)
  }

  func listSessions(limit: Int = 25, profileSlug: String? = nil) async throws -> [ZhermexSessionDTO] {
    return try await sendJSON(
      path: "/sessions?limit=\(limit)&include_crons=true",
      method: "GET",
      profileSlug: profileSlug
    )
  }

  func searchSessions(
    query: String,
    limit: Int = 15,
    profileSlug: String? = nil
  ) async throws -> [ZhermexSessionSearchDTO] {
    let encoded = query.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? query
    return try await sendJSON(
      path: "/sessions/search?q=\(encoded)&limit=\(limit)",
      method: "GET",
      profileSlug: profileSlug
    )
  }

  func ask(
    prompt: String,
    sessionId: String?,
    profileSlug: String?,
    modelOverride: String?
  ) async throws -> ZhermexAskResult {
    let trimmedPrompt = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmedPrompt.isEmpty else {
      throw ZhermexIntentError.emptyPrompt
    }

    let trimmedModel = modelOverride?.trimmingCharacters(in: .whitespacesAndNewlines)
    let resolvedModel = (trimmedModel?.isEmpty == false) ? trimmedModel : nil

    let targetSessionId: String
    var sessionTitle = "Zhermex"
    var afterSeq = 0

    if let existingId = sessionId?.trimmingCharacters(in: .whitespacesAndNewlines),
      !existingId.isEmpty
    {
      let detail: SessionDetailDTO = try await sendJSON(
        path: "/sessions/\(encodePathSegment(existingId))",
        method: "GET",
        profileSlug: profileSlug
      )
      targetSessionId = existingId
      sessionTitle = detail.session.title
      afterSeq = detail.latestSeq
      if let resolvedModel {
        let _: ZhermexSessionDTO = try await sendJSON(
          path: "/sessions/\(encodePathSegment(existingId))",
          method: "PATCH",
          body: UpdateSessionModelBody(modelOverride: resolvedModel),
          profileSlug: profileSlug
        )
      }
    } else {
      let created: ZhermexSessionDTO = try await sendJSON(
        path: "/sessions",
        method: "POST",
        body: CreateSessionBody(title: nil, modelOverride: resolvedModel),
        profileSlug: profileSlug
      )
      targetSessionId = created.id
      sessionTitle = created.title
      afterSeq = 0
    }

    let sent: SendMessageResponseDTO = try await sendJSON(
      path: "/sessions/\(encodePathSegment(targetSessionId))/messages",
      method: "POST",
      body: SendMessageBody(content: trimmedPrompt),
      profileSlug: profileSlug
    )

    let streamedFallback = try await streamRunUntilSettled(
      sessionId: targetSessionId,
      runId: sent.runId,
      afterSeq: afterSeq,
      profileSlug: profileSlug
    )

    if let detail: SessionDetailDTO = try? await sendJSON(
      path: "/sessions/\(encodePathSegment(targetSessionId))",
      method: "GET",
      profileSlug: profileSlug
    ) {
      sessionTitle = detail.session.title
      if let committed = extractAssistantReply(from: detail.messages, runId: sent.runId),
        !committed.isEmpty
      {
        return ZhermexAskResult(
          sessionId: targetSessionId,
          sessionTitle: sessionTitle,
          reply: committed
        )
      }
    }

    let fallbackTrimmed = streamedFallback.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !fallbackTrimmed.isEmpty else {
      throw ZhermexIntentError.emptyReply
    }

    return ZhermexAskResult(
      sessionId: targetSessionId,
      sessionTitle: sessionTitle,
      reply: fallbackTrimmed
    )
  }

  private func streamRunUntilSettled(
    sessionId: String,
    runId: String,
    afterSeq: Int,
    profileSlug: String?
  ) async throws -> String {
    let request = try buildRequest(
      path: "/sessions/\(encodePathSegment(sessionId))/stream?after_seq=\(afterSeq)",
      method: "GET",
      accept: "text/event-stream",
      profileSlug: profileSlug
    )

    let sessionConfig = URLSessionConfiguration.ephemeral
    sessionConfig.timeoutIntervalForRequest = 180
    sessionConfig.timeoutIntervalForResource = 300
    let session = URLSession(configuration: sessionConfig)
    defer { session.finishTasksAndInvalidate() }

    let (bytes, response) = try await session.bytes(for: request)
    guard let http = response as? HTTPURLResponse else {
      throw ZhermexIntentError.invalidResponse
    }
    guard (200..<300).contains(http.statusCode) else {
      throw ZhermexIntentError.httpError(
        status: http.statusCode,
        message: HTTPURLResponse.localizedString(forStatusCode: http.statusCode)
      )
    }

    let decoder = JSONDecoder()
    var currentTurnText = ""
    var lastNonEmptyText = ""
    var dataLines: [String] = []

    func processFrame() throws -> Bool {
      guard !dataLines.isEmpty else { return false }
      let payload = dataLines.joined(separator: "\n")
      dataLines.removeAll(keepingCapacity: true)

      guard let data = payload.data(using: .utf8),
        let event = try? decoder.decode(StreamEventEnvelope.self, from: data)
      else {
        return false
      }

      guard event.runId == runId else { return false }

      switch event.type {
      case "text_delta":
        if let delta = event.delta {
          currentTurnText += delta
          if !currentTurnText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            lastNonEmptyText = currentTurnText
          }
        }
        return false
      case "message_committed":
        if event.role == "assistant" {
          if !currentTurnText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            lastNonEmptyText = currentTurnText
          }
          currentTurnText = ""
        }
        return false
      case "run_completed":
        return true
      case "run_failed":
        throw ZhermexIntentError.runFailed(event.error ?? "Unknown error")
      case "run_cancelled":
        throw ZhermexIntentError.runCancelled
      default:
        return false
      }
    }

    var lineBuffer: [UInt8] = []
    lineBuffer.reserveCapacity(1024)

    for try await byte in bytes {
      if byte == 0x0A {
        if lineBuffer.last == 0x0D {
          lineBuffer.removeLast()
        }
        let line = String(decoding: lineBuffer, as: UTF8.self)
        lineBuffer.removeAll(keepingCapacity: true)

        if line.isEmpty {
          if try processFrame() {
            break
          }
          continue
        }
        if line.hasPrefix("data:") {
          var value = String(line.dropFirst(5))
          if value.hasPrefix(" ") {
            value.removeFirst()
          }
          dataLines.append(value)
        }
      } else {
        lineBuffer.append(byte)
      }
    }

    if !lineBuffer.isEmpty {
      if lineBuffer.last == 0x0D {
        lineBuffer.removeLast()
      }
      let line = String(decoding: lineBuffer, as: UTF8.self)
      if line.hasPrefix("data:") {
        var value = String(line.dropFirst(5))
        if value.hasPrefix(" ") {
          value.removeFirst()
        }
        dataLines.append(value)
      }
    }

    if !dataLines.isEmpty {
      _ = try processFrame()
    }

    let trimmedCurrent = currentTurnText.trimmingCharacters(in: .whitespacesAndNewlines)
    if !trimmedCurrent.isEmpty {
      return trimmedCurrent
    }
    return lastNonEmptyText.trimmingCharacters(in: .whitespacesAndNewlines)
  }

  private func extractAssistantReply(from messages: [MessageDTO], runId: String) -> String? {
    let runAssistantMessages = messages.filter { $0.role == "assistant" && $0.runId == runId }
    let candidates =
      runAssistantMessages.isEmpty
      ? messages.filter { $0.role == "assistant" }
      : runAssistantMessages

    for message in candidates.reversed() {
      let text = message.parts
        .filter { $0.type == "text" }
        .compactMap(\.text)
        .joined(separator: "\n")
        .trimmingCharacters(in: .whitespacesAndNewlines)
      if !text.isEmpty {
        return text
      }
    }
    return nil
  }

  private func sendJSON<Response: Decodable>(
    path: String,
    method: String,
    profileSlug: String?
  ) async throws -> Response {
    let request = try buildRequest(
      path: path,
      method: method,
      accept: "application/json",
      profileSlug: profileSlug
    )
    return try await performJSON(request)
  }

  private func sendJSON<Body: Encodable, Response: Decodable>(
    path: String,
    method: String,
    body: Body,
    profileSlug: String?
  ) async throws -> Response {
    var request = try buildRequest(
      path: path,
      method: method,
      accept: "application/json",
      profileSlug: profileSlug
    )
    request.setValue("application/json", forHTTPHeaderField: "Content-Type")
    request.httpBody = try JSONEncoder().encode(body)
    return try await performJSON(request)
  }

  private func performJSON<Response: Decodable>(_ request: URLRequest) async throws -> Response {
    let (data, response) = try await URLSession.shared.data(for: request)
    guard let http = response as? HTTPURLResponse else {
      throw ZhermexIntentError.invalidResponse
    }
    guard (200..<300).contains(http.statusCode) else {
      let message =
        (try? JSONDecoder().decode(ServerErrorEnvelope.self, from: data).error)
        ?? HTTPURLResponse.localizedString(forStatusCode: http.statusCode)
      throw ZhermexIntentError.httpError(status: http.statusCode, message: message)
    }
    return try JSONDecoder().decode(Response.self, from: data)
  }

  private func buildRequest(
    path: String,
    method: String,
    accept: String,
    profileSlug: String?
  ) throws -> URLRequest {
    guard let url = URL(string: "\(config.serverUrl)/api/v1\(path)") else {
      throw ZhermexIntentError.invalidServerUrl
    }
    var request = URLRequest(url: url)
    request.httpMethod = method
    request.timeoutInterval = 30
    request.setValue(accept, forHTTPHeaderField: "Accept")
    request.setValue("Bearer \(config.token)", forHTTPHeaderField: "Authorization")

    let resolvedProfile =
      profileSlug?.trimmingCharacters(in: .whitespacesAndNewlines).nonEmpty
      ?? config.profileSlug
    if let resolvedProfile {
      request.setValue(resolvedProfile, forHTTPHeaderField: "X-Zhermex-Profile")
    }
    return request
  }

  private func encodePathSegment(_ value: String) -> String {
    value.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? value
  }
}

extension String {
  fileprivate nonisolated var nonEmpty: String? {
    isEmpty ? nil : self
  }
}
