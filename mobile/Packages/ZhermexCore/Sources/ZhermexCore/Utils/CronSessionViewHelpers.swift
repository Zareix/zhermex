import Foundation

/// Presentation mode for sessions spawned by a scheduled cron job.
public enum CronViewMode: Sendable, Equatable {
  case simplified
  case thread
}

/// Returns `true` when the session was spawned by a cron job (`prompt` or `script`).
public func isCronSession(_ session: SessionRecord?) -> Bool {
  guard let session else { return false }
  if session.source == "cron" { return true }
  if let cronId = session.cronId, !cronId.isEmpty { return true }
  return false
}

/// Strips the leading `[Cron] ` prefix added by the backend scheduler.
public func cleanCronTitle(_ title: String?) -> String {
  let raw = title?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
  guard !raw.isEmpty else { return "Cron result" }

  if let range = raw.range(of: #"^\[cron\]\s*"#, options: [.regularExpression, .caseInsensitive]) {
    let stripped = raw[range.upperBound...].trimmingCharacters(in: .whitespacesAndNewlines)
    if !stripped.isEmpty {
      return stripped
    }
  }
  return raw
}

/// Defaults cron sessions to the simplified reader view until the user sends a follow-up message.
public func defaultCronViewMode(session: SessionRecord?, messages: [MessageRecord]) -> CronViewMode {
  guard isCronSession(session) else { return .thread }
  var userCount = 0
  for msg in messages where msg.role == .user {
    userCount += 1
    if userCount > 1 {
      return .thread
    }
  }
  return .simplified
}

private func hasRenderableAssistantOutput(_ parts: [ContentPart]) -> Bool {
  parts.contains { part in
    switch part {
    case .text(let value):
      return !value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    case .attachment, .imageUrl, .embedUrl:
      return true
    case .thinking, .toolCall, .toolResult:
      return false
    }
  }
}

/// Picks the last assistant message that carries visible output (text, images, HTML embeds, or files).
public func selectCronOutputMessage(from messages: [MessageRecord]) -> MessageRecord? {
  messages.last { msg in
    msg.role == .assistant && hasRenderableAssistantOutput(msg.parts)
  }
}

/// Validates an external `MEDIA:<url>` target (`http`/`https`, non-empty host, no embedded credentials)
/// and returns the normalized URL plus a concise display label (`host/path`).
public func parseSafeEmbedUrl(_ raw: String) -> (url: URL, label: String)? {
  let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
  guard !trimmed.isEmpty, trimmed.utf8.count <= 2048 else { return nil }
  guard let components = URLComponents(string: trimmed),
    let scheme = components.scheme?.lowercased(),
    scheme == "http" || scheme == "https",
    let host = components.host, !host.isEmpty,
    components.user == nil, components.password == nil,
    let url = components.url
  else {
    return nil
  }
  let portSuffix = components.port.map { ":\($0)" } ?? ""
  let path = components.path == "/" ? "" : components.path
  return (url, "\(host)\(portSuffix)\(path)")
}
