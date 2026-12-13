import Foundation

public struct SessionActivityEvent: Codable, Sendable, Equatable {
  public let sessionId: String
  public let isRunning: Bool

  enum CodingKeys: String, CodingKey {
    case sessionId = "session_id"
    case isRunning = "is_running"
  }
}

/// Streams live run-activity transitions across all user profiles from `GET /api/v1/events`.
public enum ActivityStreamClient {
  public static func stream(
    baseUrl: String,
    token: String?,
    profileSlug: String?,
    urlSession: URLSession = .shared
  ) -> AsyncStream<SessionActivityEvent> {
    AsyncStream { continuation in
      let task = Task {
        let normalized = normalizeServerUrl(baseUrl)
        guard let url = URL(string: "\(normalized)/api/v1/events") else {
          continuation.finish()
          return
        }

        var backoffSeconds: UInt64 = 1
        let decoder = JSONDecoder()

        while !Task.isCancelled {
          var request = URLRequest(url: url)
          request.httpMethod = "GET"
          request.setValue("text/event-stream", forHTTPHeaderField: "Accept")
          request.setValue("no-cache", forHTTPHeaderField: "Cache-Control")
          if let token, !token.isEmpty {
            request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
          }
          if let profileSlug, !profileSlug.isEmpty {
            request.setValue(profileSlug, forHTTPHeaderField: "X-Zhermex-Profile")
          }

          do {
            let (bytes, response) = try await urlSession.bytes(for: request)
            if let http = response as? HTTPURLResponse {
              if http.statusCode == 401 || http.statusCode == 403 || http.statusCode == 404 {
                continuation.finish()
                return
              }
              guard (200..<300).contains(http.statusCode) else {
                throw URLError(.badServerResponse)
              }
            }

            backoffSeconds = 1
            var parser = SSEParser()
            var chunk = Data()
            chunk.reserveCapacity(1024)

            for try await byte in bytes {
              if Task.isCancelled { break }
              chunk.append(byte)
              if byte == 0x0A || chunk.count >= 1024 {
                for frame in parser.feed(chunk) {
                  if frame.event == nil || frame.event == "activity",
                    let data = frame.data.data(using: .utf8),
                    let event = try? decoder.decode(SessionActivityEvent.self, from: data)
                  {
                    continuation.yield(event)
                  }
                }
                chunk.removeAll(keepingCapacity: true)
              }
            }
          } catch {
            if Task.isCancelled { break }
          }

          if Task.isCancelled { break }
          try? await Task.sleep(for: .seconds(backoffSeconds))
          backoffSeconds = min(backoffSeconds * 2, 15)
        }
        continuation.finish()
      }

      continuation.onTermination = { _ in
        task.cancel()
      }
    }
  }
}
