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
