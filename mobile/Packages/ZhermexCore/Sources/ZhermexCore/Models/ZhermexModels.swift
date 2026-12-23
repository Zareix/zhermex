import Foundation

// MARK: - Dynamic JSON Value

public enum JSONValue: Sendable, Hashable, Codable {
  case null
  case bool(Bool)
  case int(Int)
  case double(Double)
  case string(String)
  case array([JSONValue])
  case object([String: JSONValue])

  public init(from decoder: Decoder) throws {
    let container = try decoder.singleValueContainer()
    if container.decodeNil() {
      self = .null
    } else if let bool = try? container.decode(Bool.self) {
      self = .bool(bool)
    } else if let int = try? container.decode(Int.self) {
      self = .int(int)
    } else if let double = try? container.decode(Double.self) {
      self = .double(double)
    } else if let string = try? container.decode(String.self) {
      self = .string(string)
    } else if let array = try? container.decode([JSONValue].self) {
      self = .array(array)
    } else if let dict = try? container.decode([String: JSONValue].self) {
      self = .object(dict)
    } else {
      throw DecodingError.dataCorruptedError(
        in: container,
        debugDescription: "Unsupported JSON value"
      )
    }
  }

  public func encode(to encoder: Encoder) throws {
    var container = encoder.singleValueContainer()
    switch self {
    case .null:
      try container.encodeNil()
    case .bool(let value):
      try container.encode(value)
    case .int(let value):
      try container.encode(value)
    case .double(let value):
      try container.encode(value)
    case .string(let value):
      try container.encode(value)
    case .array(let value):
      try container.encode(value)
    case .object(let value):
      try container.encode(value)
    }
  }

  public var stringValue: String? {
    if case .string(let value) = self { return value }
    return nil
  }

  public var objectValue: [String: JSONValue]? {
    if case .object(let value) = self { return value }
    return nil
  }

  public func prettyPrinted() -> String {
    switch self {
    case .null:
      return ""
    case .string(let s):
      return s
    default:
      let encoder = JSONEncoder()
      encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
      guard let data = try? encoder.encode(self),
        let str = String(data: data, encoding: .utf8)
      else {
        return ""
      }
      return str
    }
  }

  /// Builds a dynamic JSON tree from a typed `Encodable` value.
  public init(encoding value: some Encodable) throws {
    self = try JSONDecoder().decode(JSONValue.self, from: JSONEncoder().encode(value))
  }
}

// MARK: - Health & Observability

public struct HealthResponse: Codable, Sendable, Equatable {
  public let status: String
  public let version: String
}

public struct UsageTotals: Codable, Sendable, Equatable {
  public let runsTotal: Int
  public let runsCompleted: Int
  public let runsFailed: Int
  public let runsCancelled: Int
  public let turnsTotal: Int
  public let promptTokens: Int
  public let completionTokens: Int
  public let totalTokens: Int
  public let cachedTokens: Int?
  public let cacheReadInputTokens: Int?
  public let cacheReadTokens: Int?
  public let cacheCreationInputTokens: Int?
  public let cacheHitRate: Double?
  public let avgTtftMs: Double?
  public let avgDurationMs: Double?
  public let estimatedCostUsd: Double?

  enum CodingKeys: String, CodingKey {
    case runsTotal = "runs_total"
    case runsCompleted = "runs_completed"
    case runsFailed = "runs_failed"
    case runsCancelled = "runs_cancelled"
    case turnsTotal = "turns_total"
    case promptTokens = "prompt_tokens"
    case completionTokens = "completion_tokens"
    case totalTokens = "total_tokens"
    case cachedTokens = "cached_tokens"
    case cacheReadInputTokens = "cache_read_input_tokens"
    case cacheReadTokens = "cache_read_tokens"
    case cacheCreationInputTokens = "cache_creation_input_tokens"
    case cacheHitRate = "cache_hit_rate"
    case avgTtftMs = "avg_ttft_ms"
    case avgDurationMs = "avg_duration_ms"
    case estimatedCostUsd = "estimated_cost_usd"
  }
}

public struct SourceBucket: Codable, Sendable, Equatable {
  public let runs: Int
  public let promptTokens: Int
  public let completionTokens: Int
  public let totalTokens: Int
  public let cachedTokens: Int?
  public let cacheReadInputTokens: Int?
  public let cacheReadTokens: Int?
  public let cacheCreationInputTokens: Int?
  public let cacheHitRate: Double?
  public let estimatedCostUsd: Double?

  enum CodingKeys: String, CodingKey {
    case runs
    case promptTokens = "prompt_tokens"
    case completionTokens = "completion_tokens"
    case totalTokens = "total_tokens"
    case cachedTokens = "cached_tokens"
    case cacheReadInputTokens = "cache_read_input_tokens"
    case cacheReadTokens = "cache_read_tokens"
    case cacheCreationInputTokens = "cache_creation_input_tokens"
    case cacheHitRate = "cache_hit_rate"
    case estimatedCostUsd = "estimated_cost_usd"
  }
}

public struct SourceSplitStats: Codable, Sendable, Equatable {
  public let chat: SourceBucket
  public let cron: SourceBucket
}

public struct DailyUsagePoint: Codable, Sendable, Equatable, Identifiable {
  public var id: String { date }
  public let date: String
  public let runs: Int
  public let chatRuns: Int
  public let cronRuns: Int
  public let promptTokens: Int
  public let completionTokens: Int
  public let totalTokens: Int
  public let cachedTokens: Int?
  public let cacheReadInputTokens: Int?
  public let cacheReadTokens: Int?
  public let cacheCreationInputTokens: Int?
  public let cacheHitRate: Double?
  public let estimatedCostUsd: Double?

  enum CodingKeys: String, CodingKey {
    case date, runs
    case chatRuns = "chat_runs"
    case cronRuns = "cron_runs"
    case promptTokens = "prompt_tokens"
    case completionTokens = "completion_tokens"
    case totalTokens = "total_tokens"
    case cachedTokens = "cached_tokens"
    case cacheReadInputTokens = "cache_read_input_tokens"
    case cacheReadTokens = "cache_read_tokens"
    case cacheCreationInputTokens = "cache_creation_input_tokens"
    case cacheHitRate = "cache_hit_rate"
    case estimatedCostUsd = "estimated_cost_usd"
  }
}

public struct ModelUsageStat: Codable, Sendable, Equatable, Identifiable {
  public var id: String { model }
  public let model: String
  public let runs: Int
  public let promptTokens: Int
  public let completionTokens: Int
  public let totalTokens: Int
  public let cachedTokens: Int?
  public let cacheReadInputTokens: Int?
  public let cacheReadTokens: Int?
  public let cacheCreationInputTokens: Int?
  public let cacheHitRate: Double?
  public let avgTtftMs: Double?
  public let avgDurationMs: Double?
  public let estimatedCostUsd: Double?

  enum CodingKeys: String, CodingKey {
    case model, runs
    case promptTokens = "prompt_tokens"
    case completionTokens = "completion_tokens"
    case totalTokens = "total_tokens"
    case cachedTokens = "cached_tokens"
    case cacheReadInputTokens = "cache_read_input_tokens"
    case cacheReadTokens = "cache_read_tokens"
    case cacheCreationInputTokens = "cache_creation_input_tokens"
    case cacheHitRate = "cache_hit_rate"
    case avgTtftMs = "avg_ttft_ms"
    case avgDurationMs = "avg_duration_ms"
    case estimatedCostUsd = "estimated_cost_usd"
  }
}

public struct ToolUsageStat: Codable, Sendable, Equatable, Identifiable {
  public var id: String { "\(mcpServer ?? "native"):\(toolName)" }
  public let toolName: String
  public let mcpServer: String?
  public let calls: Int
  public let errors: Int
  public let errorRate: Double
  public let avgDurationMs: Double
  public let maxDurationMs: Double

  enum CodingKeys: String, CodingKey {
    case toolName = "tool_name"
    case mcpServer = "mcp_server"
    case calls, errors
    case errorRate = "error_rate"
    case avgDurationMs = "avg_duration_ms"
    case maxDurationMs = "max_duration_ms"
  }
}

public struct McpServerUsageStat: Codable, Sendable, Equatable, Identifiable {
  public var id: String { server }
  public let server: String
  public let calls: Int
  public let errors: Int
  public let errorRate: Double
  public let avgDurationMs: Double

  enum CodingKeys: String, CodingKey {
    case server, calls, errors
    case errorRate = "error_rate"
    case avgDurationMs = "avg_duration_ms"
  }
}

public struct UsageStatsResponse: Codable, Sendable, Equatable {
  public let profile: String
  public let from: String
  public let to: String
  public let totals: UsageTotals
  public let bySource: SourceSplitStats
  public let daily: [DailyUsagePoint]
  public let byModel: [ModelUsageStat]
  public let tools: [ToolUsageStat]
  public let mcpServers: [McpServerUsageStat]

  enum CodingKeys: String, CodingKey {
    case profile, from, to, totals, daily, tools
    case bySource = "by_source"
    case byModel = "by_model"
    case mcpServers = "mcp_servers"
  }
}

public struct ActiveRunsHealth: Codable, Sendable, Equatable {
  public let profileCount: Int
  public let totalCount: Int
  public let activeSessionIds: [String]

  enum CodingKeys: String, CodingKey {
    case profileCount = "profile_count"
    case totalCount = "total_count"
    case activeSessionIds = "active_session_ids"
  }
}

public struct McpServerHealthItem: Codable, Sendable, Equatable, Identifiable {
  public var id: String { name }
  public let name: String
  public let enabled: Bool
  public let connected: Bool
  public let toolsCount: Int
  public let error: String?

  enum CodingKeys: String, CodingKey {
    case name, enabled, connected, error
    case toolsCount = "tools_count"
  }
}

public struct McpHealthSummary: Codable, Sendable, Equatable {
  public let total: Int
  public let enabled: Int
  public let connected: Int
  public let failed: Int
  public let servers: [McpServerHealthItem]
}

public struct StorageHealthSummary: Codable, Sendable, Equatable {
  public let globalDbBytes: Int
  public let profileDbBytes: Int
  public let profileSessionsCount: Int
  public let profileMessagesCount: Int
  public let profileRunsCount: Int

  enum CodingKeys: String, CodingKey {
    case globalDbBytes = "global_db_bytes"
    case profileDbBytes = "profile_db_bytes"
    case profileSessionsCount = "profile_sessions_count"
    case profileMessagesCount = "profile_messages_count"
    case profileRunsCount = "profile_runs_count"
  }
}

public struct ScheduledCronItem: Codable, Sendable, Equatable, Identifiable {
  public let id: String
  public let name: String
  public let kind: CronKind
  public let schedule: String
  public let timezone: String
  public let nextRunAt: String
  public let lastStatus: String?

  enum CodingKeys: String, CodingKey {
    case id, name, kind, schedule, timezone
    case nextRunAt = "next_run_at"
    case lastStatus = "last_status"
  }
}

public struct CronsHealthSummary: Codable, Sendable, Equatable {
  public let total: Int
  public let enabled: Int
  public let running: Int
  public let nextScheduled: [ScheduledCronItem]

  enum CodingKeys: String, CodingKey {
    case total, enabled, running
    case nextScheduled = "next_scheduled"
  }
}

public struct ObservabilityHealthSummary: Codable, Sendable, Equatable {
  public let logFormat: String
  public let otlpEnabled: Bool
  public let otlpProtocol: String
  public let otlpServiceName: String
  public let otlpCaptureContent: Bool

  enum CodingKeys: String, CodingKey {
    case logFormat = "log_format"
    case otlpEnabled = "otlp_enabled"
    case otlpProtocol = "otlp_protocol"
    case otlpServiceName = "otlp_service_name"
    case otlpCaptureContent = "otlp_capture_content"
  }
}

public struct HealthDetailsResponse: Codable, Sendable, Equatable {
  public let status: String
  public let version: String
  public let uptimeSecs: Int
  public let profile: String
  public let activeRuns: ActiveRunsHealth
  public let mcp: McpHealthSummary
  public let storage: StorageHealthSummary
  public let crons: CronsHealthSummary
  public let observability: ObservabilityHealthSummary

  enum CodingKeys: String, CodingKey {
    case status, version, profile, mcp, storage, crons, observability
    case uptimeSecs = "uptime_secs"
    case activeRuns = "active_runs"
  }
}

// MARK: - Auth & Profiles

public struct UserRecord: Codable, Sendable, Equatable, Identifiable {
  public let id: String
  public let username: String
  public let role: String
  public let defaultProfileId: String
  public let createdAt: String

  enum CodingKeys: String, CodingKey {
    case id, username, role
    case defaultProfileId = "default_profile_id"
    case createdAt = "created_at"
  }
}

public struct ProfileAvatar: Codable, Sendable, Equatable, Hashable {
  public let bot: String
  public let color: String?
  public let shading: String?
  public let hat: String?
  public let glasses: String?
  public let headphones: Bool?
  public let bowTie: Bool?
  public let face: String?

  public init(
    bot: String,
    color: String? = nil,
    shading: String? = nil,
    hat: String? = nil,
    glasses: String? = nil,
    headphones: Bool? = nil,
    bowTie: Bool? = nil,
    face: String? = nil
  ) {
    self.bot = bot
    self.color = color
    self.shading = shading
    self.hat = hat
    self.glasses = glasses
    self.headphones = headphones
    self.bowTie = bowTie
    self.face = face
  }

  enum CodingKeys: String, CodingKey {
    case bot, color, shading, hat, glasses, headphones, face
    case bowTie = "bow_tie"
  }
}

public struct ProfileRecord: Codable, Sendable, Equatable, Hashable, Identifiable {
  public let id: String
  public let ownerUserId: String
  public let slug: String
  public let displayName: String
  public let enabled: Bool
  public let createdAt: String
  public let avatar: ProfileAvatar?

  enum CodingKeys: String, CodingKey {
    case id, slug, enabled, avatar
    case ownerUserId = "owner_user_id"
    case displayName = "display_name"
    case createdAt = "created_at"
  }
}

/// Tri-state avatar patch matching `PATCH /api/v1/profiles/{slug}` semantics:
/// absent = unchanged, explicit `null` = reset to auto-derived avatar, object = set custom avatar.
public enum ProfileAvatarUpdate: Sendable, Equatable {
  case unchanged
  case resetToAuto
  case set(ProfileAvatar)
}

public struct UpdateProfileRequest: Encodable, Sendable, Equatable {
  public let displayName: String?
  public let avatar: ProfileAvatarUpdate

  public init(displayName: String? = nil, avatar: ProfileAvatarUpdate = .unchanged) {
    self.displayName = displayName
    self.avatar = avatar
  }

  enum CodingKeys: String, CodingKey {
    case displayName = "display_name"
    case avatar
  }

  public func encode(to encoder: Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    if let displayName {
      try container.encode(displayName, forKey: .displayName)
    }
    switch avatar {
    case .unchanged:
      break
    case .resetToAuto:
      try container.encodeNil(forKey: .avatar)
    case .set(let value):
      try container.encode(value, forKey: .avatar)
    }
  }
}

public struct AuthStatusResponse: Codable, Sendable, Equatable {
  public let needsSetup: Bool
  public let authenticated: Bool
  public let user: UserRecord?
  public let activeProfile: ProfileRecord?
  /// `nil` on servers predating Code orchestration.
  public let codeEnabled: Bool?
  /// `nil` on servers predating per-profile Code availability.
  public let codeEnabledByProfile: [String: Bool]?

  enum CodingKeys: String, CodingKey {
    case authenticated, user
    case needsSetup = "needs_setup"
    case activeProfile = "active_profile"
    case codeEnabled = "code_enabled"
    case codeEnabledByProfile = "code_enabled_by_profile"
  }
}

public struct AuthSuccessResponse: Codable, Sendable, Equatable {
  public let token: String
  public let user: UserRecord
  public let activeProfile: ProfileRecord

  enum CodingKeys: String, CodingKey {
    case token, user
    case activeProfile = "active_profile"
  }
}

public struct AuthMeResponse: Codable, Sendable, Equatable {
  public let user: UserRecord
  public let activeProfile: ProfileRecord
  /// `nil` on servers predating Code orchestration.
  public let codeEnabled: Bool?
  /// `nil` on servers predating per-profile Code availability.
  public let codeEnabledByProfile: [String: Bool]?

  enum CodingKeys: String, CodingKey {
    case user
    case activeProfile = "active_profile"
    case codeEnabled = "code_enabled"
    case codeEnabledByProfile = "code_enabled_by_profile"
  }
}

public struct AuthTokenRecord: Codable, Sendable, Equatable, Identifiable {
  public let id: String
  public let userId: String
  public let label: String
  public let expiresAt: String?
  public let lastUsedAt: String?
  public let createdAt: String

  enum CodingKeys: String, CodingKey {
    case id, label
    case userId = "user_id"
    case expiresAt = "expires_at"
    case lastUsedAt = "last_used_at"
    case createdAt = "created_at"
  }
}

public struct CreatedTokenResponse: Codable, Sendable, Equatable {
  public let record: AuthTokenRecord
  public let token: String
}

// MARK: - Sessions, Messages & Runs

public struct SessionRecord: Codable, Sendable, Equatable, Hashable, Identifiable {
  public let id: String
  public var title: String
  public let source: String
  public let cronId: String?
  public var modelOverride: String?
  public var archived: Bool
  public var summary: String?
  public var summaryThroughMessageId: String?
  public let createdAt: String
  public var updatedAt: String

  enum CodingKeys: String, CodingKey {
    case id, title, source, archived, summary
    case cronId = "cron_id"
    case modelOverride = "model_override"
    case summaryThroughMessageId = "summary_through_message_id"
    case createdAt = "created_at"
    case updatedAt = "updated_at"
  }
}

public struct SessionListItem: Codable, Sendable, Equatable, Hashable, Identifiable {
  public let id: String
  public var title: String
  public let source: String
  public let cronId: String?
  public var modelOverride: String?
  public var archived: Bool
  public var summary: String?
  public var summaryThroughMessageId: String?
  public let createdAt: String
  public var updatedAt: String
  public var isRunning: Bool
  public let profileSlug: String?

  enum CodingKeys: String, CodingKey {
    case id, title, source, archived, summary
    case cronId = "cron_id"
    case modelOverride = "model_override"
    case summaryThroughMessageId = "summary_through_message_id"
    case createdAt = "created_at"
    case updatedAt = "updated_at"
    case isRunning = "is_running"
    case profileSlug = "profile_slug"
  }
}

public struct SessionSearchResult: Codable, Sendable, Equatable, Identifiable {
  public var id: String { "\(sessionId):\(messageId)" }
  public let sessionId: String
  public let sessionTitle: String
  public let messageId: String
  public let snippet: String

  enum CodingKeys: String, CodingKey {
    case snippet
    case sessionId = "session_id"
    case sessionTitle = "session_title"
    case messageId = "message_id"
  }
}

public struct CompactSessionResponse: Codable, Sendable, Equatable {
  public let compacted: Bool
  public let compactedMessages: Int
  public let summary: String?
  public let summaryThroughMessageId: String?

  enum CodingKeys: String, CodingKey {
    case compacted, summary
    case compactedMessages = "compacted_messages"
    case summaryThroughMessageId = "summary_through_message_id"
  }
}

public enum MessageRole: String, Codable, Sendable, Equatable {
  case system
  case user
  case assistant
  case tool
}

public enum ContentPart: Codable, Sendable, Equatable {
  case text(String)
  case thinking(String)
  case imageUrl(String)
  case embedUrl(String)
  case toolCall(id: String, name: String, arguments: JSONValue)
  case toolResult(toolCallId: String, content: String, isError: Bool)
  case attachment(id: String, filename: String, mimeType: String, sizeBytes: Int)

  enum CodingKeys: String, CodingKey {
    case type, text, url, id, name, arguments, content, filename
    case toolCallId = "tool_call_id"
    case isError = "is_error"
    case mimeType = "mime_type"
    case sizeBytes = "size_bytes"
  }

  public init(from decoder: Decoder) throws {
    let container = try decoder.container(keyedBy: CodingKeys.self)
    let type = try container.decode(String.self, forKey: .type)
    switch type {
    case "text":
      self = .text(try container.decode(String.self, forKey: .text))
    case "thinking":
      self = .thinking(try container.decode(String.self, forKey: .text))
    case "image_url":
      self = .imageUrl(try container.decode(String.self, forKey: .url))
    case "embed_url":
      self = .embedUrl(try container.decode(String.self, forKey: .url))
    case "tool_call":
      let id = try container.decode(String.self, forKey: .id)
      let name = try container.decode(String.self, forKey: .name)
      let arguments = (try? container.decode(JSONValue.self, forKey: .arguments)) ?? .null
      self = .toolCall(id: id, name: name, arguments: arguments)
    case "tool_result":
      let toolCallId = try container.decode(String.self, forKey: .toolCallId)
      let content = try container.decode(String.self, forKey: .content)
      let isError = (try? container.decode(Bool.self, forKey: .isError)) ?? false
      self = .toolResult(toolCallId: toolCallId, content: content, isError: isError)
    case "attachment":
      let id = try container.decode(String.self, forKey: .id)
      let filename = try container.decode(String.self, forKey: .filename)
      let mimeType = try container.decode(String.self, forKey: .mimeType)
      let sizeBytes = try container.decode(Int.self, forKey: .sizeBytes)
      self = .attachment(id: id, filename: filename, mimeType: mimeType, sizeBytes: sizeBytes)
    default:
      self = .text("")
    }
  }

  public func encode(to encoder: Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    switch self {
    case .text(let text):
      try container.encode("text", forKey: .type)
      try container.encode(text, forKey: .text)
    case .thinking(let text):
      try container.encode("thinking", forKey: .type)
      try container.encode(text, forKey: .text)
    case .imageUrl(let url):
      try container.encode("image_url", forKey: .type)
      try container.encode(url, forKey: .url)
    case .embedUrl(let url):
      try container.encode("embed_url", forKey: .type)
      try container.encode(url, forKey: .url)
    case .toolCall(let id, let name, let arguments):
      try container.encode("tool_call", forKey: .type)
      try container.encode(id, forKey: .id)
      try container.encode(name, forKey: .name)
      try container.encode(arguments, forKey: .arguments)
    case .toolResult(let toolCallId, let content, let isError):
      try container.encode("tool_result", forKey: .type)
      try container.encode(toolCallId, forKey: .toolCallId)
      try container.encode(content, forKey: .content)
      try container.encode(isError, forKey: .isError)
    case .attachment(let id, let filename, let mimeType, let sizeBytes):
      try container.encode("attachment", forKey: .type)
      try container.encode(id, forKey: .id)
      try container.encode(filename, forKey: .filename)
      try container.encode(mimeType, forKey: .mimeType)
      try container.encode(sizeBytes, forKey: .sizeBytes)
    }
  }
}

public enum MessageContentPayload: Sendable, Equatable {
  case text(String)
  case parts([ContentPart])
}

public struct TokenUsage: Codable, Sendable, Equatable {
  public let promptTokens: Int
  public let completionTokens: Int
  public let totalTokens: Int
  public let cachedTokens: Int?
  public let cacheReadInputTokens: Int?
  public let cacheCreationInputTokens: Int?

  public init(
    promptTokens: Int,
    completionTokens: Int,
    totalTokens: Int,
    cachedTokens: Int? = nil,
    cacheReadInputTokens: Int? = nil,
    cacheCreationInputTokens: Int? = nil
  ) {
    self.promptTokens = promptTokens
    self.completionTokens = completionTokens
    self.totalTokens = totalTokens
    self.cachedTokens = cachedTokens
    self.cacheReadInputTokens = cacheReadInputTokens
    self.cacheCreationInputTokens = cacheCreationInputTokens
  }

  enum CodingKeys: String, CodingKey {
    case promptTokens = "prompt_tokens"
    case completionTokens = "completion_tokens"
    case totalTokens = "total_tokens"
    case cachedTokens = "cached_tokens"
    case cacheReadInputTokens = "cache_read_input_tokens"
    case cacheCreationInputTokens = "cache_creation_input_tokens"
  }
}

public struct MessageRecord: Codable, Sendable, Equatable, Identifiable {
  public let id: String
  public let sessionId: String
  public let runId: String?
  public let role: MessageRole
  public let parts: [ContentPart]
  public let usage: TokenUsage?
  public let createdAt: String

  public init(
    id: String,
    sessionId: String,
    runId: String?,
    role: MessageRole,
    parts: [ContentPart],
    usage: TokenUsage?,
    createdAt: String
  ) {
    self.id = id
    self.sessionId = sessionId
    self.runId = runId
    self.role = role
    self.parts = parts
    self.usage = usage
    self.createdAt = createdAt
  }

  enum CodingKeys: String, CodingKey {
    case id, role, parts, usage
    case sessionId = "session_id"
    case runId = "run_id"
    case createdAt = "created_at"
  }
}

public struct RunRecord: Codable, Sendable, Equatable, Identifiable {
  public let id: String
  public let sessionId: String
  public let status: String
  public let startedAt: String
  public let finishedAt: String?
  public let error: String?
  public let lastSeq: Int
  public let modelUsed: String?
  public let usage: TokenUsage?
  public let ttftMs: Double?
  public let turnsCount: Int?
  public let durationMs: Double?

  enum CodingKeys: String, CodingKey {
    case id, status, error, usage
    case sessionId = "session_id"
    case startedAt = "started_at"
    case finishedAt = "finished_at"
    case lastSeq = "last_seq"
    case modelUsed = "model_used"
    case ttftMs = "ttft_ms"
    case turnsCount = "turns_count"
    case durationMs = "duration_ms"
  }
}

public struct PendingSecretRequest: Codable, Sendable, Equatable, Identifiable {
  public let requestId: String
  public let label: String
  public let description: String
  public let name: String
  public let createdAt: String

  public var id: String { requestId }

  public init(
    requestId: String,
    label: String,
    description: String,
    name: String,
    createdAt: String
  ) {
    self.requestId = requestId
    self.label = label
    self.description = description
    self.name = name
    self.createdAt = createdAt
  }

  enum CodingKeys: String, CodingKey {
    case label, description, name
    case requestId = "request_id"
    case createdAt = "created_at"
  }
}

public enum SecretResolutionStatus: String, Codable, Sendable, Equatable {
  case provided
  case cancelled
  case timeout
}

public struct SubmitRunSecretResponse: Codable, Sendable, Equatable {
  public let requestId: String
  public let name: String
  public let status: SecretResolutionStatus

  enum CodingKeys: String, CodingKey {
    case name, status
    case requestId = "request_id"
  }
}

public struct SessionDetailResponse: Codable, Sendable, Equatable {
  public let session: SessionRecord
  public let messages: [MessageRecord]
  public let activeRun: RunRecord?
  public let runs: [RunRecord]?
  public let latestSeq: Int
  public let pendingSecrets: [PendingSecretRequest]?

  enum CodingKeys: String, CodingKey {
    case session, messages, runs
    case activeRun = "active_run"
    case latestSeq = "latest_seq"
    case pendingSecrets = "pending_secrets"
  }
}

public struct SendMessageResponse: Codable, Sendable, Equatable {
  public let runId: String
  public let messageId: String
  public let queued: Bool?
  public let position: Int?

  enum CodingKeys: String, CodingKey {
    case queued, position
    case runId = "run_id"
    case messageId = "message_id"
  }
}

public struct SteerResponse: Codable, Sendable, Equatable {
  public let runId: String
  public let messageId: String

  enum CodingKeys: String, CodingKey {
    case runId = "run_id"
    case messageId = "message_id"
  }
}

public struct AttachmentUploadResponse: Codable, Sendable, Equatable, Identifiable {
  public let id: String
  public let filename: String
  public let mimeType: String
  public let sizeBytes: Int
  public let isImage: Bool
  public let createdAt: String
  public let url: String

  enum CodingKeys: String, CodingKey {
    case id, filename, url
    case mimeType = "mime_type"
    case sizeBytes = "size_bytes"
    case isImage = "is_image"
    case createdAt = "created_at"
  }
}

public struct QueuedMessageRecord: Codable, Sendable, Equatable, Identifiable {
  public let id: String
  public let sessionId: String
  public let position: Int
  public let parts: [ContentPart]
  public let createdAt: String

  enum CodingKeys: String, CodingKey {
    case id, position, parts
    case sessionId = "session_id"
    case createdAt = "created_at"
  }
}

public struct QueueDrainResponse: Codable, Sendable, Equatable {
  public let drained: Bool
  public let runId: String?

  enum CodingKeys: String, CodingKey {
    case drained
    case runId = "run_id"
  }
}

public struct CancelRunResponse: Codable, Sendable, Equatable {
  public let cancelled: Bool
}

// MARK: - Config, Models, Memory, Skills, MCP, Crons

public struct ModelConfig: Codable, Sendable, Equatable {
  public let provider: String
  public let name: String
  public let temperature: Double?
  public let maxTokens: Int?

  enum CodingKeys: String, CodingKey {
    case provider, name, temperature
    case maxTokens = "max_tokens"
  }
}

public struct ProviderModelInfo: Codable, Sendable, Equatable, Identifiable {
  public let id: String
  public let name: String?
  public let ownedBy: String?
  public let supportsVision: Bool?

  enum CodingKeys: String, CodingKey {
    case id, name
    case ownedBy = "owned_by"
    case supportsVision = "supports_vision"
  }
}

public struct ProviderModelsResponse: Codable, Sendable, Equatable {
  public let provider: String
  public let supported: Bool
  public let models: [ProviderModelInfo]
  public let error: String?
}

public enum MemoryTarget: String, Codable, Sendable, CaseIterable, Identifiable {
  case memory
  case user
  case soul

  public var id: String { rawValue }

  public var displayTitle: String {
    switch self {
    case .memory: return "Memory"
    case .user: return "User"
    case .soul: return "Soul"
    }
  }
}

public struct MemoryResponse: Codable, Sendable, Equatable {
  public let target: MemoryTarget
  public let content: String
  public let chars: Int
  public let recommendedChars: Int

  enum CodingKeys: String, CodingKey {
    case target, content, chars
    case recommendedChars = "recommended_chars"
  }
}

public struct SkillInfo: Codable, Sendable, Equatable, Identifiable {
  public var id: String { slug }
  public let slug: String
  public let name: String
  public let description: String
  public let category: String?

  public init(slug: String, name: String, description: String, category: String? = nil) {
    self.slug = slug
    self.name = name
    self.description = description
    self.category = category
  }
}

public struct SkillDetail: Codable, Sendable, Equatable, Identifiable {
  public var id: String { slug }
  public let slug: String
  public let name: String
  public let description: String
  public let content: String
  public let files: [String]
}

public struct McpToolInfo: Codable, Sendable, Equatable, Identifiable {
  public var id: String { fullName }
  public let name: String
  public let fullName: String
  public let description: String

  enum CodingKeys: String, CodingKey {
    case name, description
    case fullName = "full_name"
  }
}

public struct McpServerStatus: Codable, Sendable, Equatable, Identifiable {
  public var id: String { name }
  public let name: String
  public let transport: String
  public let enabled: Bool
  public let connected: Bool
  public let tools: [McpToolInfo]
  public let error: String?
}

public struct NotificationsConfigSummary: Codable, Sendable, Equatable {
  public let defaultNotifier: String?
  public let onLongRunSecs: Int?
  public let onCronFailure: Bool

  enum CodingKeys: String, CodingKey {
    case defaultNotifier = "default_notifier"
    case onLongRunSecs = "on_long_run_secs"
    case onCronFailure = "on_cron_failure"
  }
}

public struct WebFetchConfigSummary: Codable, Sendable, Equatable {
  public let provider: String
  public let command: String
}

public struct WebSearchConfigSummary: Codable, Sendable, Equatable {
  public let provider: String
  public let url: String
  public let command: String
}

public struct ToolsConfigSummary: Codable, Sendable, Equatable {
  public let webFetch: WebFetchConfigSummary
  public let webSearch: WebSearchConfigSummary

  enum CodingKeys: String, CodingKey {
    case webFetch = "web_fetch"
    case webSearch = "web_search"
  }
}

public struct ProfileConfigFull: Codable, Sendable, Equatable {
  public let model: ModelConfig
  public let visionModel: ModelConfig?
  public let notifications: NotificationsConfigSummary
  public let tools: ToolsConfigSummary
  public let code: ProfileCodeConfig?

  enum CodingKeys: String, CodingKey {
    case model, notifications, tools, code
    case visionModel = "vision_model"
  }
}

public struct UploadsConfig: Codable, Sendable, Equatable {
  public let maxFileBytes: Int
  public let maxFilesPerMessage: Int
  public let maxMessageTotalBytes: Int
  public let maxInlineTextBytes: Int
  public let maxInlineTotalBytes: Int

  enum CodingKeys: String, CodingKey {
    case maxFileBytes = "max_file_bytes"
    case maxFilesPerMessage = "max_files_per_message"
    case maxMessageTotalBytes = "max_message_total_bytes"
    case maxInlineTextBytes = "max_inline_text_bytes"
    case maxInlineTotalBytes = "max_inline_total_bytes"
  }
}

public struct GlobalConfigSummary: Codable, Sendable, Equatable {
  public let uploads: UploadsConfig?
  public let integrations: IntegrationsConfig?
}

public struct ConfigFullResponse: Codable, Sendable, Equatable {
  public let profile: ProfileConfigFull
  public let global: GlobalConfigSummary?
  public let profileYaml: String
  public let globalYaml: String
  public let providers: [String]
  public let notifiers: [String]
  /// `nil` on servers predating Code orchestration.
  public let codeEnabled: Bool?
  /// Verbatim `profile` / `global` objects. `PUT /config` replaces the whole stored document,
  /// so forms must send these back with only their own keys changed or every other setting is lost.
  public let profileObject: JSONValue
  public let globalObject: JSONValue?

  enum CodingKeys: String, CodingKey {
    case profile, global, providers, notifiers
    case profileYaml = "profile_yaml"
    case globalYaml = "global_yaml"
    case codeEnabled = "code_enabled"
  }

  public init(from decoder: Decoder) throws {
    let container = try decoder.container(keyedBy: CodingKeys.self)
    profile = try container.decode(ProfileConfigFull.self, forKey: .profile)
    global = try container.decodeIfPresent(GlobalConfigSummary.self, forKey: .global)
    profileYaml = try container.decode(String.self, forKey: .profileYaml)
    globalYaml = try container.decode(String.self, forKey: .globalYaml)
    providers = try container.decode([String].self, forKey: .providers)
    notifiers = try container.decode([String].self, forKey: .notifiers)
    codeEnabled = try container.decodeIfPresent(Bool.self, forKey: .codeEnabled)
    profileObject = try container.decode(JSONValue.self, forKey: .profile)
    globalObject = try container.decodeIfPresent(JSONValue.self, forKey: .global)
  }
}

public struct TestNotifyResponse: Codable, Sendable, Equatable {
  public let sent: Bool
  public let notifier: String
}

public enum ApnsEnvironment: String, Codable, Sendable, Equatable {
  case sandbox
  case production
}

public struct ApnsDeviceRecord: Codable, Sendable, Identifiable, Equatable {
  public let id: String
  public let userId: String
  public let deviceToken: String
  public let environment: ApnsEnvironment
  public let pushToStartToken: String?
  public let label: String
  public let createdAt: String
  public let updatedAt: String

  enum CodingKeys: String, CodingKey {
    case id, environment, label
    case userId = "user_id"
    case deviceToken = "device_token"
    case pushToStartToken = "push_to_start_token"
    case createdAt = "created_at"
    case updatedAt = "updated_at"
  }
}

public struct ApnsDevicesResponse: Codable, Sendable, Equatable {
  public let devices: [ApnsDeviceRecord]
}

public struct LiveActivityRegistrationResponse: Codable, Sendable, Equatable {
  public let runId: String
  public let sessionId: String
  public let registered: Bool
  public let runStatus: String?

  enum CodingKeys: String, CodingKey {
    case registered
    case runId = "run_id"
    case sessionId = "session_id"
    case runStatus = "run_status"
  }
}

public enum CronKind: String, Codable, Sendable, Equatable, CaseIterable {
  case prompt
  case script
  case code
}

public enum CronNotifyPolicy: String, Codable, Sendable, Equatable, CaseIterable, Identifiable {
  case never
  case onError = "on_error"
  case onOutput = "on_output"
  case always

  public var id: String { rawValue }
}

public enum CronPayload: Codable, Sendable, Equatable {
  case prompt(prompt: String, skills: [String], preflight: String?, modelOverride: String?)
  case script(command: String, cwd: String?)
  case code(dryRun: Bool, maxPerRun: Int?)

  enum CodingKeys: String, CodingKey {
    case kind, prompt, skills, preflight, command, cwd
    case modelOverride = "model_override"
    case dryRun = "dry_run"
    case maxPerRun = "max_per_run"
  }

  public init(from decoder: Decoder) throws {
    let container = try decoder.container(keyedBy: CodingKeys.self)
    let kind = try container.decode(CronKind.self, forKey: .kind)
    switch kind {
    case .prompt:
      self = .prompt(
        prompt: try container.decode(String.self, forKey: .prompt),
        skills: (try? container.decode([String].self, forKey: .skills)) ?? [],
        preflight: try container.decodeIfPresent(String.self, forKey: .preflight),
        modelOverride: try container.decodeIfPresent(String.self, forKey: .modelOverride)
      )
    case .script:
      self = .script(
        command: try container.decode(String.self, forKey: .command),
        cwd: try container.decodeIfPresent(String.self, forKey: .cwd)
      )
    case .code:
      self = .code(
        dryRun: (try? container.decode(Bool.self, forKey: .dryRun)) ?? false,
        maxPerRun: try? container.decode(Int.self, forKey: .maxPerRun)
      )
    }
  }

  public func encode(to encoder: Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    switch self {
    case .prompt(let prompt, let skills, let preflight, let modelOverride):
      try container.encode(CronKind.prompt, forKey: .kind)
      try container.encode(prompt, forKey: .prompt)
      try container.encode(skills, forKey: .skills)
      try container.encode(preflight, forKey: .preflight)
      try container.encode(modelOverride, forKey: .modelOverride)
    case .script(let command, let cwd):
      try container.encode(CronKind.script, forKey: .kind)
      try container.encode(command, forKey: .command)
      try container.encode(cwd, forKey: .cwd)
    case .code(let dryRun, let maxPerRun):
      try container.encode(CronKind.code, forKey: .kind)
      try container.encode(dryRun, forKey: .dryRun)
      // Omitted rather than `null`: a server field declared with a default (not `Option`) rejects null.
      try container.encodeIfPresent(maxPerRun, forKey: .maxPerRun)
    }
  }
}

public struct CronRecord: Codable, Sendable, Equatable, Identifiable {
  public let id: String
  public let name: String
  public let enabled: Bool
  public let schedule: String
  public let timezone: String
  public let kind: CronKind
  public let payload: CronPayload
  public let notifyPolicy: CronNotifyPolicy
  public let notifierName: String?
  public let notifyGroup: String?
  public let hideFromSessions: Bool
  public let nextRunAt: String?
  public let lastRunAt: String?
  public let lastStatus: String?
  public let createdAt: String
  public let updatedAt: String

  enum CodingKeys: String, CodingKey {
    case id, name, enabled, schedule, timezone, kind, payload
    case notifyPolicy = "notify_policy"
    case notifierName = "notifier_name"
    case notifyGroup = "notify_group"
    case hideFromSessions = "hide_from_sessions"
    case nextRunAt = "next_run_at"
    case lastRunAt = "last_run_at"
    case lastStatus = "last_status"
    case createdAt = "created_at"
    case updatedAt = "updated_at"
  }
}

public struct CronRunRecord: Codable, Sendable, Equatable, Identifiable {
  public let id: String
  public let cronId: String
  public let runId: String?
  public let sessionId: String?
  public let status: String
  public let exitCode: Int?
  public let outputExcerpt: String?
  public let startedAt: String
  public let finishedAt: String?

  enum CodingKeys: String, CodingKey {
    case id, status
    case cronId = "cron_id"
    case runId = "run_id"
    case sessionId = "session_id"
    case exitCode = "exit_code"
    case outputExcerpt = "output_excerpt"
    case startedAt = "started_at"
    case finishedAt = "finished_at"
  }
}

public struct CronDetailResponse: Codable, Sendable, Equatable {
  public let cron: CronRecord
  public let runs: [CronRunRecord]
  public let isRunning: Bool

  enum CodingKeys: String, CodingKey {
    case cron, runs
    case isRunning = "is_running"
  }
}

public struct TriggerCronResponse: Codable, Sendable, Equatable {
  public let triggered: Bool
  public let cronId: String

  enum CodingKeys: String, CodingKey {
    case triggered
    case cronId = "cron_id"
  }
}

// MARK: - Code Orchestration (GitHub issues → T3 Code)

public enum CodeTier: String, Codable, Sendable, Equatable, CaseIterable, Identifiable {
  case low
  case high

  public var id: String { rawValue }
}

/// Optional tier override for a manual launch; `auto` keeps the label-based resolution.
public enum CodeTierPreference: String, Codable, Sendable, Equatable, CaseIterable, Identifiable {
  case auto
  case low
  case high

  public var id: String { rawValue }
}

public enum CodeIssueStatus: String, Codable, Sendable, Equatable, CaseIterable {
  case eligible
  case relaunchDue = "relaunch_due"
  case launched
  case prOpen = "pr_open"
  case failed
  case skipped
  case blocked

  /// Issues worth acting on; `skipped` and `blocked` stay hidden unless asked for.
  public var isActive: Bool {
    switch self {
    case .eligible, .relaunchDue, .launched, .prOpen, .failed: return true
    case .skipped, .blocked: return false
    }
  }
}

public struct EvaluatedIssue: Codable, Sendable, Equatable, Identifiable {
  public var id: String { "\(repo)#\(number)" }

  public let repo: String
  public let t3Project: String
  public let baseRef: String
  public let number: Int
  public let title: String
  public let url: String
  public let author: String
  public let labels: [String]
  public let status: CodeIssueStatus
  public let statusReason: String?
  public let tier: CodeTier
  public let model: String
  public let humanCommentsCount: Int
  public let lastHumanCommentAuthor: String?
  public let lastHumanCommentAt: String?
  public let openPrNumber: Int?
  public let openPrUrl: String?
  public let blockedBy: [Int]
  public let launchedAt: String?
  public let launchCount: Int
  public let environmentId: String?
  public let threadId: String?
  public let threadUrl: String?
  public let lastError: String?
  public let isRelaunch: Bool

  enum CodingKeys: String, CodingKey {
    case repo, number, title, url, author, labels, status, tier, model
    case t3Project = "t3_project"
    case baseRef = "base_ref"
    case statusReason = "status_reason"
    case humanCommentsCount = "human_comments_count"
    case lastHumanCommentAuthor = "last_human_comment_author"
    case lastHumanCommentAt = "last_human_comment_at"
    case openPrNumber = "open_pr_number"
    case openPrUrl = "open_pr_url"
    case blockedBy = "blocked_by"
    case launchedAt = "launched_at"
    case launchCount = "launch_count"
    case environmentId = "environment_id"
    case threadId = "thread_id"
    case threadUrl = "thread_url"
    case lastError = "last_error"
    case isRelaunch = "is_relaunch"
  }

  /// Launching while a PR is open requires `force: true` and an explicit user confirmation.
  public var hasOpenPr: Bool {
    status == .prOpen || openPrNumber != nil
  }
}

public struct CodeIssuesResponse: Codable, Sendable, Equatable {
  public let issues: [EvaluatedIssue]
  public let repoErrors: [String]

  enum CodingKeys: String, CodingKey {
    case issues
    case repoErrors = "repo_errors"
  }

  public init(issues: [EvaluatedIssue], repoErrors: [String] = []) {
    self.issues = issues
    self.repoErrors = repoErrors
  }

  /// Accepts `{ "issues": [...], "repo_errors": [...] }` as well as a bare issue array.
  public init(from decoder: Decoder) throws {
    let single = try decoder.singleValueContainer()
    if let list = try? single.decode([EvaluatedIssue].self) {
      issues = list
      repoErrors = []
      return
    }
    let container = try decoder.container(keyedBy: CodingKeys.self)
    issues = try container.decode([EvaluatedIssue].self, forKey: .issues)
    repoErrors = (try? container.decode([String].self, forKey: .repoErrors)) ?? []
  }
}

public struct CodeLaunchOutcome: Codable, Sendable, Equatable, Identifiable {
  public var id: String { "\(repo)#\(issueNumber)" }

  public let repo: String
  public let issueNumber: Int
  public let issueTitle: String
  public let issueUrl: String
  public let t3Project: String
  public let tier: CodeTier
  public let model: String
  public let dryRun: Bool
  public let isRelaunch: Bool
  public let humanCommentsCount: Int
  public let status: String
  public let environmentId: String?
  public let threadId: String?
  public let threadUrl: String?
  public let error: String?

  enum CodingKeys: String, CodingKey {
    case repo, tier, model, status, error
    case issueNumber = "issue_number"
    case issueTitle = "issue_title"
    case issueUrl = "issue_url"
    case t3Project = "t3_project"
    case dryRun = "dry_run"
    case isRelaunch = "is_relaunch"
    case humanCommentsCount = "human_comments_count"
    case environmentId = "environment_id"
    case threadId = "thread_id"
    case threadUrl = "thread_url"
  }
}

public struct CodeCycleReport: Codable, Sendable, Equatable {
  public let dryRun: Bool
  public let scannedRepos: Int
  public let launched: [CodeLaunchOutcome]
  public let remainingEligible: [EvaluatedIssue]
  public let repoErrors: [String]
  public let markdown: String

  enum CodingKeys: String, CodingKey {
    case launched, markdown
    case dryRun = "dry_run"
    case scannedRepos = "scanned_repos"
    case remainingEligible = "remaining_eligible"
    case repoErrors = "repo_errors"
  }
}

public struct CodeThreadLaunchOutcome: Codable, Sendable, Equatable {
  public let id: String?
  public let repo: String
  public let t3Project: String
  public let title: String
  public let prompt: String
  public let tier: CodeTier
  public let model: String
  public let baseRef: String
  public let dryRun: Bool
  public let status: String
  public let environmentId: String?
  public let threadId: String?
  public let threadUrl: String?
  public let error: String?
  public let launchedAt: String?

  enum CodingKeys: String, CodingKey {
    case id, repo, title, prompt, tier, model, status, error
    case t3Project = "t3_project"
    case baseRef = "base_ref"
    case dryRun = "dry_run"
    case environmentId = "environment_id"
    case threadId = "thread_id"
    case threadUrl = "thread_url"
    case launchedAt = "launched_at"
  }
}

public struct CodeThreadLaunch: Codable, Sendable, Equatable, Identifiable {
  public let id: String
  public let repo: String
  public let t3Project: String
  public let title: String
  public let prompt: String
  public let status: String
  public let tier: CodeTier
  public let model: String
  public let baseRef: String
  public let environmentId: String?
  public let threadId: String?
  public let threadUrl: String?
  public let error: String?
  public let launchedAt: String
  public let updatedAt: String

  enum CodingKeys: String, CodingKey {
    case id, repo, title, prompt, status, tier, model, error
    case t3Project = "t3_project"
    case baseRef = "base_ref"
    case environmentId = "environment_id"
    case threadId = "thread_id"
    case threadUrl = "thread_url"
    case launchedAt = "launched_at"
    case updatedAt = "updated_at"
  }
}

public struct WorkerSkillInfo: Codable, Sendable, Equatable, Identifiable {
  public var id: String { name }

  public let name: String
  public let description: String

  public init(name: String, description: String = "") {
    self.name = name
    self.description = description
  }

  enum CodingKeys: String, CodingKey {
    case name, description
  }

  public init(from decoder: Decoder) throws {
    let container = try decoder.container(keyedBy: CodingKeys.self)
    name = try container.decode(String.self, forKey: .name)
    description = (try? container.decode(String.self, forKey: .description)) ?? ""
  }
}

/// Helper for detecting and inserting `$skill` mentions in standalone Code thread prompts.
public struct CodeSkillMention: Sendable, Equatable {
  public let range: Range<String.Index>
  public let query: String

  /// Finds an active `$query` mention at the end of `text` preceded by start-of-string or whitespace.
  public static func findTrailingMention(in text: String) -> CodeSkillMention? {
    var cursor = text.endIndex
    while cursor > text.startIndex {
      let prev = text.index(before: cursor)
      let ch = text[prev]
      if ch.isASCII, ch.isLetter || ch.isNumber || ch == "_" || ch == "-" {
        cursor = prev
      } else {
        break
      }
    }
    guard cursor > text.startIndex else { return nil }
    let dollarIdx = text.index(before: cursor)
    guard text[dollarIdx] == "$" else { return nil }
    if dollarIdx > text.startIndex {
      let beforeDollar = text[text.index(before: dollarIdx)]
      guard beforeDollar.isWhitespace else { return nil }
    }
    return CodeSkillMention(range: dollarIdx..<text.endIndex, query: String(text[cursor..<text.endIndex]))
  }

  /// Replaces a trailing `$query` mention with `$skillName `, or appends `$skillName ` cleanly.
  public static func apply(skillName: String, to text: String) -> String {
    let inserted = "$\(skillName) "
    if let match = findTrailingMention(in: text) {
      var updated = text
      updated.replaceSubrange(match.range, with: inserted)
      return updated
    }
    if text.isEmpty {
      return inserted
    }
    if let last = text.last, last.isWhitespace {
      return "\(text)\(inserted)"
    }
    return "\(text) \(inserted)"
  }
}

/// Shared shape of the tracker (GitHub) and worker (T3 Code) connectivity diagnostics.
public struct CodeConnectionStatus: Codable, Sendable, Equatable {
  public let ok: Bool
  public let kind: String
  public let identity: String?
  public let detail: String?
  public let error: String?
}

public struct CodeTestResult: Codable, Sendable, Equatable {
  public let tracker: CodeConnectionStatus
  public let worker: CodeConnectionStatus
}

// MARK: - Code Configuration (global `integrations` + profile `code`)

public struct T3CodeIntegrationConfig: Codable, Sendable, Equatable {
  public let url: String
  public let publicUrl: String
  public let threadUrlTemplate: String?
  public let token: String

  public init(
    url: String,
    publicUrl: String = "https://app.t3.codes",
    threadUrlTemplate: String? = nil,
    token: String
  ) {
    self.url = url
    self.publicUrl = publicUrl
    self.threadUrlTemplate = threadUrlTemplate
    self.token = token
  }

  enum CodingKeys: String, CodingKey {
    case url, token
    case publicUrl = "public_url"
    case threadUrlTemplate = "thread_url_template"
  }
}

public struct GitHubIntegrationConfig: Codable, Sendable, Equatable {
  public let token: String

  public init(token: String) {
    self.token = token
  }
}

public struct IntegrationsConfig: Codable, Sendable, Equatable {
  public let t3Code: T3CodeIntegrationConfig
  public let github: GitHubIntegrationConfig

  public init(
    t3Code: T3CodeIntegrationConfig = T3CodeIntegrationConfig(url: "", token: ""),
    github: GitHubIntegrationConfig = GitHubIntegrationConfig(token: "")
  ) {
    self.t3Code = t3Code
    self.github = github
  }

  enum CodingKeys: String, CodingKey {
    case github
    case t3Code = "t3_code"
  }
}

public struct CodeRepoConfig: Codable, Sendable, Equatable {
  public let repo: String
  public let t3Project: String
  public let baseRef: String?

  public init(repo: String, t3Project: String, baseRef: String? = nil) {
    self.repo = repo
    self.t3Project = t3Project
    self.baseRef = baseRef
  }

  enum CodingKeys: String, CodingKey {
    case repo
    case t3Project = "t3_project"
    case baseRef = "base_ref"
  }
}

public struct CodeModelsConfig: Codable, Sendable, Equatable {
  public let high: String
  public let low: String

  public init(high: String, low: String) {
    self.high = high
    self.low = low
  }
}

/// Defaults mirror `ProfileCodeConfig::default()` in `zhermex-core`.
public struct ProfileCodeConfig: Codable, Sendable, Equatable {
  public let repos: [CodeRepoConfig]
  public let maxPerRun: Int
  public let retryAfterDays: Int
  public let skipLabels: [String]
  public let tierHighLabel: String
  public let tierLowLabel: String
  public let models: CodeModelsConfig

  public init(
    repos: [CodeRepoConfig] = [],
    maxPerRun: Int = 2,
    retryAfterDays: Int = 7,
    skipLabels: [String] = [
      "draft", "renovate", "dependencies", "question", "wontfix", "blocked", "needs-info", "invalid",
      "duplicate"
    ],
    tierHighLabel: String = "tier:high",
    tierLowLabel: String = "tier:low",
    models: CodeModelsConfig = CodeModelsConfig(
      high: "antigravity:gemini-4-neon",
      low: "opencode:opencode-go/deepseek-v4.1-flash"
    )
  ) {
    self.repos = repos
    self.maxPerRun = maxPerRun
    self.retryAfterDays = retryAfterDays
    self.skipLabels = skipLabels
    self.tierHighLabel = tierHighLabel
    self.tierLowLabel = tierLowLabel
    self.models = models
  }

  enum CodingKeys: String, CodingKey {
    case repos, models
    case maxPerRun = "max_per_run"
    case retryAfterDays = "retry_after_days"
    case skipLabels = "skip_labels"
    case tierHighLabel = "tier_high_label"
    case tierLowLabel = "tier_low_label"
  }
}

// MARK: - Session SSE Events & Live State

public struct SessionEvent: Codable, Sendable, Equatable {
  public let seq: Int
  public let runId: String
  public let sessionId: String
  public let timestamp: String
  public let payload: Payload

  public init(seq: Int, runId: String, sessionId: String, timestamp: String, payload: Payload) {
    self.seq = seq
    self.runId = runId
    self.sessionId = sessionId
    self.timestamp = timestamp
    self.payload = payload
  }

  public enum Payload: Sendable, Equatable {
    case runStarted(model: String)
    case thinkingDelta(delta: String)
    case textDelta(delta: String)
    case toolStarted(toolCallId: String, name: String, arguments: JSONValue)
    case toolOutput(toolCallId: String, chunk: String)
    case toolFinished(toolCallId: String, content: String, isError: Bool)
    case messageCommitted(messageId: String, role: MessageRole)
    case contextCompacted(compactedMessages: Int, summaryChars: Int)
    case sessionUpdated(
      targetSessionId: String,
      title: String?,
      archived: Bool?,
      modelOverride: String?,
      hasModelOverride: Bool
    )
    case sessionDeleted(targetSessionId: String)
    case runCompleted(usage: TokenUsage?, durationMs: Double?)
    case runFailed(error: String)
    case runCancelled
    case runSteered(messageId: String)
    case messageQueued(messageId: String, position: Int)
    case messageDequeued(messageId: String, position: Int)
    case queueDrained(messageId: String, position: Int)
    case secretRequested(requestId: String, label: String, description: String, name: String)
    case secretResolved(requestId: String, name: String, status: SecretResolutionStatus)
    case unknown(type: String)
  }

  enum CodingKeys: String, CodingKey {
    case seq, timestamp, type, model, delta, name, arguments, chunk, content, role, title, archived
    case usage, error, position, label, description, status
    case runId = "run_id"
    case sessionId = "session_id"
    case toolCallId = "tool_call_id"
    case isError = "is_error"
    case messageId = "message_id"
    case compactedMessages = "compacted_messages"
    case summaryChars = "summary_chars"
    case targetSessionId = "target_session_id"
    case modelOverride = "model_override"
    case durationMs = "duration_ms"
    case requestId = "request_id"
  }

  public init(from decoder: Decoder) throws {
    let container = try decoder.container(keyedBy: CodingKeys.self)
    self.seq = try container.decode(Int.self, forKey: .seq)
    self.runId = try container.decode(String.self, forKey: .runId)
    self.sessionId = try container.decode(String.self, forKey: .sessionId)
    self.timestamp = try container.decode(String.self, forKey: .timestamp)
    let type = try container.decode(String.self, forKey: .type)

    switch type {
    case "run_started":
      self.payload = .runStarted(model: try container.decode(String.self, forKey: .model))
    case "thinking_delta":
      self.payload = .thinkingDelta(delta: try container.decode(String.self, forKey: .delta))
    case "text_delta":
      self.payload = .textDelta(delta: try container.decode(String.self, forKey: .delta))
    case "tool_started":
      self.payload = .toolStarted(
        toolCallId: try container.decode(String.self, forKey: .toolCallId),
        name: try container.decode(String.self, forKey: .name),
        arguments: (try? container.decode(JSONValue.self, forKey: .arguments)) ?? .null
      )
    case "tool_output":
      self.payload = .toolOutput(
        toolCallId: try container.decode(String.self, forKey: .toolCallId),
        chunk: try container.decode(String.self, forKey: .chunk)
      )
    case "tool_finished":
      self.payload = .toolFinished(
        toolCallId: try container.decode(String.self, forKey: .toolCallId),
        content: try container.decode(String.self, forKey: .content),
        isError: (try? container.decode(Bool.self, forKey: .isError)) ?? false
      )
    case "message_committed":
      self.payload = .messageCommitted(
        messageId: try container.decode(String.self, forKey: .messageId),
        role: try container.decode(MessageRole.self, forKey: .role)
      )
    case "context_compacted":
      self.payload = .contextCompacted(
        compactedMessages: try container.decode(Int.self, forKey: .compactedMessages),
        summaryChars: try container.decode(Int.self, forKey: .summaryChars)
      )
    case "session_updated":
      let hasModelOverride = container.contains(.modelOverride)
      self.payload = .sessionUpdated(
        targetSessionId: try container.decode(String.self, forKey: .targetSessionId),
        title: try container.decodeIfPresent(String.self, forKey: .title),
        archived: try container.decodeIfPresent(Bool.self, forKey: .archived),
        modelOverride: try container.decodeIfPresent(String.self, forKey: .modelOverride),
        hasModelOverride: hasModelOverride
      )
    case "session_deleted":
      self.payload = .sessionDeleted(
        targetSessionId: try container.decode(String.self, forKey: .targetSessionId)
      )
    case "run_completed":
      self.payload = .runCompleted(
        usage: try container.decodeIfPresent(TokenUsage.self, forKey: .usage),
        durationMs: try container.decodeIfPresent(Double.self, forKey: .durationMs)
      )
    case "run_failed":
      self.payload = .runFailed(error: try container.decode(String.self, forKey: .error))
    case "run_cancelled":
      self.payload = .runCancelled
    case "run_steered":
      self.payload = .runSteered(messageId: try container.decode(String.self, forKey: .messageId))
    case "message_queued":
      self.payload = .messageQueued(
        messageId: try container.decode(String.self, forKey: .messageId),
        position: try container.decode(Int.self, forKey: .position)
      )
    case "message_dequeued":
      self.payload = .messageDequeued(
        messageId: try container.decode(String.self, forKey: .messageId),
        position: try container.decode(Int.self, forKey: .position)
      )
    case "queue_drained":
      self.payload = .queueDrained(
        messageId: try container.decode(String.self, forKey: .messageId),
        position: try container.decode(Int.self, forKey: .position)
      )
    case "secret_requested":
      self.payload = .secretRequested(
        requestId: try container.decode(String.self, forKey: .requestId),
        label: try container.decode(String.self, forKey: .label),
        description: try container.decode(String.self, forKey: .description),
        name: try container.decode(String.self, forKey: .name)
      )
    case "secret_resolved":
      self.payload = .secretResolved(
        requestId: try container.decode(String.self, forKey: .requestId),
        name: try container.decode(String.self, forKey: .name),
        status: try container.decode(SecretResolutionStatus.self, forKey: .status)
      )
    default:
      self.payload = .unknown(type: type)
    }
  }

  public func encode(to encoder: Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    try container.encode(seq, forKey: .seq)
    try container.encode(runId, forKey: .runId)
    try container.encode(sessionId, forKey: .sessionId)
    try container.encode(timestamp, forKey: .timestamp)
    switch payload {
    case .runStarted(let model):
      try container.encode("run_started", forKey: .type)
      try container.encode(model, forKey: .model)
    case .thinkingDelta(let delta):
      try container.encode("thinking_delta", forKey: .type)
      try container.encode(delta, forKey: .delta)
    case .textDelta(let delta):
      try container.encode("text_delta", forKey: .type)
      try container.encode(delta, forKey: .delta)
    case .toolStarted(let toolCallId, let name, let arguments):
      try container.encode("tool_started", forKey: .type)
      try container.encode(toolCallId, forKey: .toolCallId)
      try container.encode(name, forKey: .name)
      try container.encode(arguments, forKey: .arguments)
    case .toolOutput(let toolCallId, let chunk):
      try container.encode("tool_output", forKey: .type)
      try container.encode(toolCallId, forKey: .toolCallId)
      try container.encode(chunk, forKey: .chunk)
    case .toolFinished(let toolCallId, let content, let isError):
      try container.encode("tool_finished", forKey: .type)
      try container.encode(toolCallId, forKey: .toolCallId)
      try container.encode(content, forKey: .content)
      try container.encode(isError, forKey: .isError)
    case .messageCommitted(let messageId, let role):
      try container.encode("message_committed", forKey: .type)
      try container.encode(messageId, forKey: .messageId)
      try container.encode(role, forKey: .role)
    case .contextCompacted(let compactedMessages, let summaryChars):
      try container.encode("context_compacted", forKey: .type)
      try container.encode(compactedMessages, forKey: .compactedMessages)
      try container.encode(summaryChars, forKey: .summaryChars)
    case .sessionUpdated(
      let targetSessionId, let title, let archived, let modelOverride, let hasModelOverride):
      try container.encode("session_updated", forKey: .type)
      try container.encode(targetSessionId, forKey: .targetSessionId)
      try container.encodeIfPresent(title, forKey: .title)
      try container.encodeIfPresent(archived, forKey: .archived)
      if hasModelOverride {
        try container.encode(modelOverride, forKey: .modelOverride)
      }
    case .sessionDeleted(let targetSessionId):
      try container.encode("session_deleted", forKey: .type)
      try container.encode(targetSessionId, forKey: .targetSessionId)
    case .runCompleted(let usage, let durationMs):
      try container.encode("run_completed", forKey: .type)
      try container.encodeIfPresent(usage, forKey: .usage)
      try container.encodeIfPresent(durationMs, forKey: .durationMs)
    case .runFailed(let error):
      try container.encode("run_failed", forKey: .type)
      try container.encode(error, forKey: .error)
    case .runCancelled:
      try container.encode("run_cancelled", forKey: .type)
    case .runSteered(let messageId):
      try container.encode("run_steered", forKey: .type)
      try container.encode(messageId, forKey: .messageId)
    case .messageQueued(let messageId, let position):
      try container.encode("message_queued", forKey: .type)
      try container.encode(messageId, forKey: .messageId)
      try container.encode(position, forKey: .position)
    case .messageDequeued(let messageId, let position):
      try container.encode("message_dequeued", forKey: .type)
      try container.encode(messageId, forKey: .messageId)
      try container.encode(position, forKey: .position)
    case .queueDrained(let messageId, let position):
      try container.encode("queue_drained", forKey: .type)
      try container.encode(messageId, forKey: .messageId)
      try container.encode(position, forKey: .position)
    case .secretRequested(let requestId, let label, let description, let name):
      try container.encode("secret_requested", forKey: .type)
      try container.encode(requestId, forKey: .requestId)
      try container.encode(label, forKey: .label)
      try container.encode(description, forKey: .description)
      try container.encode(name, forKey: .name)
    case .secretResolved(let requestId, let name, let status):
      try container.encode("secret_resolved", forKey: .type)
      try container.encode(requestId, forKey: .requestId)
      try container.encode(name, forKey: .name)
      try container.encode(status, forKey: .status)
    case .unknown(let type):
      try container.encode(type, forKey: .type)
    }
  }
}

public enum ToolCallStatus: String, Sendable, Equatable {
  case pending
  case running
  case done
  case error
}

public struct LiveToolCall: Sendable, Equatable, Identifiable {
  public let id: String
  public let name: String
  public let arguments: JSONValue
  public var output: String
  public var status: ToolCallStatus

  public init(id: String, name: String, arguments: JSONValue, output: String, status: ToolCallStatus) {
    self.id = id
    self.name = name
    self.arguments = arguments
    self.output = output
    self.status = status
  }
}

public struct RunCompletionInfo: Sendable, Equatable {
  public let runId: String
  public let durationMs: Double

  public init(runId: String, durationMs: Double) {
    self.runId = runId
    self.durationMs = durationMs
  }
}
