import Foundation

public struct ToolResultEntry: Sendable, Equatable {
  public let content: String
  public let isError: Bool

  public init(content: String, isError: Bool) {
    self.content = content
    self.isError = isError
  }
}

public struct ResolvedToolCall: Sendable, Equatable, Identifiable {
  public let id: String
  public let name: String
  public let arguments: JSONValue
  public let status: ToolCallStatus
  public let output: String

  public init(
    id: String,
    name: String,
    arguments: JSONValue,
    status: ToolCallStatus,
    output: String
  ) {
    self.id = id
    self.name = name
    self.arguments = arguments
    self.status = status
    self.output = output
  }
}

public func collectCommittedToolCallIds(_ messages: [MessageRecord]) -> Set<String> {
  var ids = Set<String>()
  for msg in messages {
    for part in msg.parts {
      if case .toolCall(let id, _, _) = part {
        ids.insert(id)
      }
    }
  }
  return ids
}

public func filterUncommittedLiveToolCalls(
  _ liveToolCalls: [LiveToolCall],
  committedToolCallIds: Set<String>
) -> [LiveToolCall] {
  liveToolCalls.filter { !committedToolCallIds.contains($0.id) }
}

public func resolveCommittedToolCall(
  id: String,
  name: String,
  arguments: JSONValue,
  toolResults: [String: ToolResultEntry],
  liveToolsById: [String: LiveToolCall]
) -> ResolvedToolCall {
  if let result = toolResults[id] {
    return ResolvedToolCall(
      id: id,
      name: name,
      arguments: arguments,
      status: result.isError ? .error : .done,
      output: result.content
    )
  }

  if let live = liveToolsById[id] {
    return ResolvedToolCall(
      id: id,
      name: name,
      arguments: arguments,
      status: live.status,
      output: live.output
    )
  }

  return ResolvedToolCall(
    id: id,
    name: name,
    arguments: arguments,
    status: .pending,
    output: ""
  )
}

public func summarizeToolCall(name: String, arguments: JSONValue) -> String {
  let obj = arguments.objectValue ?? [:]
  func str(_ key: String) -> String {
    obj[key]?.stringValue ?? ""
  }
  func clip(_ value: String, max: Int = 44) -> String {
    value.count > max ? "\(value.prefix(max))…" : value
  }

  switch name {
  case "terminal":
    let command = str("command")
    return command.isEmpty ? "Terminal command" : "Ran \(clip(command))"
  case "execute_code":
    return "Executed Python code"
  case "read_file":
    let path = str("path")
    return path.isEmpty ? "Read file" : "Read \(clip(path))"
  case "write_file":
    let path = str("path")
    return path.isEmpty ? "Write file" : "Write \(clip(path))"
  case "patch":
    let path = str("path")
    return path.isEmpty ? "Patch file" : "Patch \(clip(path))"
  case "search_files":
    let pattern = str("pattern")
    return pattern.isEmpty ? "Search files" : "Search \"\(clip(pattern, max: 34))\""
  case "memory_read":
    let target = str("target")
    return target.isEmpty ? "Read memory" : "Read \(target)"
  case "memory_write":
    let target = str("target")
    return target.isEmpty ? "Update memory" : "Update \(target)"
  case "skill_view":
    let skillName = str("name")
    return skillName.isEmpty ? "List skills" : "View skill \(skillName)"
  case "skill_manage":
    return "Skill \(str("action")) \(str("name"))".trimmingCharacters(in: .whitespaces)
  case "session_search":
    let query = str("query")
    return query.isEmpty ? "Search sessions" : "Search sessions \"\(clip(query, max: 34))\""
  case "session_read":
    return "Read past session"
  case "session_manage":
    let action = str("action")
    return "Session \(action.isEmpty ? "manage" : action)".trimmingCharacters(in: .whitespaces)
  case "config_read":
    let scope = str("scope")
    return "Read \(scope.isEmpty ? "profile" : scope) config"
  case "config_patch":
    let scope = str("scope")
    return "Patch \(scope.isEmpty ? "profile" : scope) config"
  case "vision_analyze":
    let image = str("image")
    return image.isEmpty ? "Analyze image" : "Analyze image \(clip(image, max: 34))"
  case "web_fetch":
    let url = str("url")
    return url.isEmpty ? "Fetch web page" : "Fetch \(clip(url, max: 40))"
  case "web_search":
    let query = str("query")
    return query.isEmpty ? "Web search" : "Search web \"\(clip(query, max: 36))\""
  case "notify":
    let title = str("title")
    return title.isEmpty ? "Send notification" : "Notify \"\(clip(title, max: 34))\""
  case "cron_manage":
    let target = str("name").isEmpty ? str("id") : str("name")
    return "Cron \(str("action")) \(target)".trimmingCharacters(in: .whitespaces)
  case "mcp_reload":
    return "Reload MCP servers"
  case "request_secret":
    let label = str("label")
    return label.isEmpty ? "Request secret" : "Request secret: \(clip(label, max: 32))"
  case "secret_manage":
    return "Secret \(str("action")) \(str("name"))".trimmingCharacters(in: .whitespaces)
  default:
    if name.hasPrefix("mcp__") {
      let parts = String(name.dropFirst(5)).components(separatedBy: "__")
      if parts.count >= 2 {
        return "MCP \(parts[0]) · \(parts.dropFirst().joined(separator: "__"))"
      }
      return name
    }
    return name
  }
}

public func formatToolArgs(_ arguments: JSONValue) -> String {
  switch arguments {
  case .null:
    return ""
  case .string(let s):
    return s
  case .object(let dict) where dict.isEmpty:
    return "{}"
  case .array(let arr) where arr.isEmpty:
    return "[]"
  default:
    return arguments.prettyPrinted()
  }
}

public func formatToolBody(arguments: JSONValue, output: String) -> String {
  var sections: [String] = []
  let formattedArgs = formatToolArgs(arguments)
  if !formattedArgs.isEmpty && formattedArgs != "{}" {
    sections.append("Input:\n\(formattedArgs)")
  }
  if !output.isEmpty {
    sections.append("Output:\n\(output)")
  }
  return sections.joined(separator: "\n\n")
}

// MARK: - Tool Display Parts & Timeline Grouping

public struct ToolDisplayParts: Sendable, Equatable {
  public let action: String
  public let detail: String?

  public init(action: String, detail: String?) {
    self.action = action
    self.detail = detail
  }
}

/// Splits a tool call into a short action title (e.g. "Read file") and an optional
/// muted detail preview (e.g. "training/november-workouts.csv") for compact grouped rows.
public func toolDisplayParts(name: String, arguments: JSONValue) -> ToolDisplayParts {
  let obj = arguments.objectValue ?? [:]
  func str(_ key: String) -> String {
    obj[key]?.stringValue?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
  }
  func nonEmpty(_ value: String) -> String? {
    value.isEmpty ? nil : value
  }

  switch name {
  case "terminal":
    return ToolDisplayParts(action: "Terminal", detail: nonEmpty(str("command")))
  case "execute_code":
    return ToolDisplayParts(action: "Python", detail: nonEmpty(str("code")))
  case "read_file":
    return ToolDisplayParts(action: "Read file", detail: nonEmpty(str("path")))
  case "write_file":
    return ToolDisplayParts(action: "Write file", detail: nonEmpty(str("path")))
  case "patch":
    return ToolDisplayParts(action: "Patch file", detail: nonEmpty(str("path")))
  case "search_files":
    return ToolDisplayParts(action: "Search files", detail: nonEmpty(str("pattern")))
  case "memory_read":
    return ToolDisplayParts(action: "Read memory", detail: nonEmpty(str("target")))
  case "memory_write":
    return ToolDisplayParts(action: "Update memory", detail: nonEmpty(str("target")))
  case "skill_view":
    let skillName = str("name")
    return ToolDisplayParts(
      action: skillName.isEmpty ? "List skills" : "View skill",
      detail: nonEmpty(skillName)
    )
  case "skill_manage":
    let action = str("action")
    return ToolDisplayParts(
      action: action.isEmpty ? "Manage skill" : "Skill \(action)",
      detail: nonEmpty(str("name"))
    )
  case "session_search":
    return ToolDisplayParts(action: "Search sessions", detail: nonEmpty(str("query")))
  case "session_read":
    return ToolDisplayParts(action: "Read session", detail: nonEmpty(str("session_id")))
  case "session_manage":
    let action = str("action")
    return ToolDisplayParts(
      action: action.isEmpty ? "Session" : "Session \(action)",
      detail: nonEmpty(str("title"))
    )
  case "config_read":
    return ToolDisplayParts(action: "Read config", detail: nonEmpty(str("scope")))
  case "config_patch":
    return ToolDisplayParts(action: "Patch config", detail: nonEmpty(str("scope")))
  case "vision_analyze":
    return ToolDisplayParts(action: "Analyze image", detail: nonEmpty(str("image")))
  case "web_fetch":
    return ToolDisplayParts(action: "Fetch page", detail: nonEmpty(str("url")))
  case "web_search":
    return ToolDisplayParts(action: "Web search", detail: nonEmpty(str("query")))
  case "notify":
    return ToolDisplayParts(action: "Notify", detail: nonEmpty(str("title")))
  case "cron_manage":
    let action = str("action")
    let target = str("name").isEmpty ? str("id") : str("name")
    return ToolDisplayParts(
      action: action.isEmpty ? "Cron" : "Cron \(action)",
      detail: nonEmpty(target)
    )
  case "mcp_reload":
    return ToolDisplayParts(action: "Reload MCP", detail: nil)
  case "request_secret":
    return ToolDisplayParts(action: "Request secret", detail: nonEmpty(str("label")))
  case "secret_manage":
    let action = str("action")
    return ToolDisplayParts(
      action: action.isEmpty ? "Secret" : "Secret \(action)",
      detail: nonEmpty(str("name"))
    )
  default:
    if name.hasPrefix("mcp__") {
      let parts = String(name.dropFirst(5)).components(separatedBy: "__")
      if parts.count >= 2 {
        let server = parts[0].replacingOccurrences(of: "_", with: " ")
        let tool = parts.dropFirst().joined(separator: " ").replacingOccurrences(of: "_", with: " ")
        let firstArg = obj.keys.sorted().compactMap { key -> String? in
          guard let value = obj[key]?.stringValue?.trimmingCharacters(in: .whitespacesAndNewlines),
            !value.isEmpty
          else { return nil }
          return value
        }.first
        let detail = [tool, firstArg].compactMap { $0 }.joined(separator: " · ")
        return ToolDisplayParts(
          action: server.prefix(1).uppercased() + server.dropFirst(),
          detail: nonEmpty(detail)
        )
      }
    }
    return ToolDisplayParts(action: name, detail: nil)
  }
}

public enum ToolGroupStep: Sendable, Equatable, Identifiable {
  case thinking(id: String, text: String)
  case toolCall(id: String, name: String, arguments: JSONValue, live: LiveToolCall?)

  public var id: String {
    switch self {
    case .thinking(let id, _): return id
    case .toolCall(let id, _, _, _): return id
    }
  }
}

public enum ChatTimelineItem: Sendable, Equatable, Identifiable {
  case message(id: String, message: MessageRecord, omitToolCalls: Bool, omitThinking: Bool)
  case toolGroup(id: String, steps: [ToolGroupStep], toolCount: Int, lastMessageId: String?)

  public var id: String {
    switch self {
    case .message(let id, _, _, _): return id
    case .toolGroup(let id, _, _, _): return id
    }
  }
}

public struct ChatTimelineResult: Sendable, Equatable {
  public let items: [ChatTimelineItem]
  public let consumedLiveTools: Bool
  public let consumedLiveThinking: Bool

  public init(items: [ChatTimelineItem], consumedLiveTools: Bool, consumedLiveThinking: Bool) {
    self.items = items
    self.consumedLiveTools = consumedLiveTools
    self.consumedLiveThinking = consumedLiveThinking
  }
}

private func hasVisibleAssistantReply(_ msg: MessageRecord) -> Bool {
  msg.parts.contains { part in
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

/// Projects flat `MessageRecord`s into display timeline items, coalescing consecutive
/// tool-calling assistant turns (and optionally active uncommitted live tool calls)
/// into a single collapsible group anchored on the first tool call ID.
public func buildChatTimeline(
  messages: [MessageRecord],
  liveUncommittedTools: [LiveToolCall] = [],
  liveThinking: String = "",
  includeLiveTools: Bool = false
) -> ChatTimelineResult {
  var items: [ChatTimelineItem] = []
  var pendingSteps: [ToolGroupStep] = []
  var pendingFirstToolId: String?
  var pendingToolCount = 0
  var pendingLastMessageId: String?

  func flushGroup() {
    guard pendingToolCount > 0, let firstId = pendingFirstToolId else {
      pendingSteps = []
      pendingFirstToolId = nil
      pendingToolCount = 0
      pendingLastMessageId = nil
      return
    }
    items.append(
      .toolGroup(
        id: "tool-group-\(firstId)",
        steps: pendingSteps,
        toolCount: pendingToolCount,
        lastMessageId: pendingLastMessageId
      )
    )
    pendingSteps = []
    pendingFirstToolId = nil
    pendingToolCount = 0
    pendingLastMessageId = nil
  }

  for msg in messages {
    switch msg.role {
    case .tool, .system:
      continue
    case .user:
      flushGroup()
      items.append(.message(id: msg.id, message: msg, omitToolCalls: false, omitThinking: false))
    case .assistant:
      let toolCalls: [(id: String, name: String, arguments: JSONValue)] = msg.parts.compactMap { part in
        if case .toolCall(let id, let name, let arguments) = part {
          return (id, name, arguments)
        }
        return nil
      }
      let thinkingText = msg.parts.compactMap { part -> String? in
        if case .thinking(let value) = part, !value.isEmpty { return value }
        return nil
      }.joined(separator: "\n")

      if !toolCalls.isEmpty {
        if !thinkingText.isEmpty {
          pendingSteps.append(.thinking(id: "thinking-\(msg.id)", text: thinkingText))
        }
        for tc in toolCalls {
          if pendingFirstToolId == nil { pendingFirstToolId = tc.id }
          pendingToolCount += 1
          pendingSteps.append(
            .toolCall(id: tc.id, name: tc.name, arguments: tc.arguments, live: nil)
          )
        }
        pendingLastMessageId = msg.id

        if hasVisibleAssistantReply(msg) {
          flushGroup()
          items.append(
            .message(
              id: msg.id,
              message: msg,
              omitToolCalls: true,
              omitThinking: !thinkingText.isEmpty
            )
          )
        }
      } else {
        flushGroup()
        items.append(.message(id: msg.id, message: msg, omitToolCalls: false, omitThinking: false))
      }
    }
  }

  var consumedLiveTools = false
  var consumedLiveThinking = false

  if includeLiveTools && !liveUncommittedTools.isEmpty {
    if !liveThinking.isEmpty {
      pendingSteps.append(.thinking(id: "live-thinking", text: liveThinking))
      consumedLiveThinking = true
    }
    for tc in liveUncommittedTools {
      if pendingFirstToolId == nil { pendingFirstToolId = tc.id }
      pendingToolCount += 1
      pendingSteps.append(
        .toolCall(id: tc.id, name: tc.name, arguments: tc.arguments, live: tc)
      )
    }
    consumedLiveTools = true
  }

  flushGroup()

  return ChatTimelineResult(
    items: items,
    consumedLiveTools: consumedLiveTools,
    consumedLiveThinking: consumedLiveThinking
  )
}

private enum ToolCategory: CaseIterable {
  case reads
  case edits
  case searches
  case commands
  case fetches
  case other

  static func from(toolName: String) -> ToolCategory {
    switch toolName {
    case "read_file":
      return .reads
    case "write_file", "patch":
      return .edits
    case "search_files", "web_search", "session_search":
      return .searches
    case "terminal", "execute_code":
      return .commands
    case "web_fetch":
      return .fetches
    default:
      return .other
    }
  }

  func clause(count: Int) -> String {
    switch self {
    case .reads:
      return count == 1 ? "read a file" : "read \(count) files"
    case .edits:
      return count == 1 ? "edited a file" : "edited \(count) files"
    case .searches:
      return count == 1 ? "ran a search" : "ran \(count) searches"
    case .commands:
      return count == 1 ? "ran a command" : "ran \(count) commands"
    case .fetches:
      return count == 1 ? "fetched a page" : "fetched \(count) pages"
    case .other:
      return count == 1 ? "made a tool call" : "made \(count) tool calls"
    }
  }
}

/// Generates a compact natural-language summary for 2+ completed tool calls,
/// e.g. "Read a file and made 2 tool calls", "Read 3 files", or "Used 4 tools".
public func summarizeToolGroupNames(_ names: [String]) -> String {
  guard !names.isEmpty else { return "Used 0 tools" }
  var counts: [ToolCategory: Int] = [:]
  for name in names {
    let cat = ToolCategory.from(toolName: name)
    counts[cat, default: 0] += 1
  }

  let present = ToolCategory.allCases.filter { (counts[$0] ?? 0) > 0 }
  if present.count == 1, let only = present.first {
    if only == .other {
      return "Used \(names.count) tools"
    }
    let clause = only.clause(count: counts[only] ?? 0)
    return clause.prefix(1).uppercased() + clause.dropFirst()
  }
  if present.count == 2 {
    let first = present[0].clause(count: counts[present[0]] ?? 0)
    let second = present[1].clause(count: counts[present[1]] ?? 0)
    let combined = "\(first) and \(second)"
    return combined.prefix(1).uppercased() + combined.dropFirst()
  }
  return "Used \(names.count) tools"
}
