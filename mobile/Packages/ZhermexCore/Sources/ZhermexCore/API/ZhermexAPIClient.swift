import Foundation

public struct APIClientError: Error, LocalizedError, Sendable, Equatable {
  public let status: Int
  public let message: String

  public init(status: Int, message: String) {
    self.status = status
    self.message = message
  }

  public var errorDescription: String? {
    message
  }
}

public enum AuthOverride: Sendable, Equatable {
  case stored
  case none
  case bearer(String)
}

public enum ProfileOverride: Sendable, Equatable {
  case stored
  case none
  case slug(String)
}

public enum NullableField<Value: Encodable & Sendable>: Sendable {
  case unchanged
  case null
  case value(Value)
}

public enum ConfigScope: String, Codable, Sendable {
  case profile
  case global
}

public struct CreateCronRequest: Encodable, Sendable {
  public let name: String
  public let enabled: Bool
  public let schedule: String
  public let timezone: String
  public let payload: CronPayload
  public let notifyPolicy: CronNotifyPolicy
  public let notifierName: String?
  public let notifyGroup: String?
  public let hideFromSessions: Bool

  public init(
    name: String,
    enabled: Bool,
    schedule: String,
    timezone: String,
    payload: CronPayload,
    notifyPolicy: CronNotifyPolicy,
    notifierName: String? = nil,
    notifyGroup: String? = nil,
    hideFromSessions: Bool = false
  ) {
    self.name = name
    self.enabled = enabled
    self.schedule = schedule
    self.timezone = timezone
    self.payload = payload
    self.notifyPolicy = notifyPolicy
    self.notifierName = notifierName
    self.notifyGroup = notifyGroup
    self.hideFromSessions = hideFromSessions
  }

  enum CodingKeys: String, CodingKey {
    case name, enabled, schedule, timezone, payload
    case notifyPolicy = "notify_policy"
    case notifierName = "notifier_name"
    case notifyGroup = "notify_group"
    case hideFromSessions = "hide_from_sessions"
  }
}

public struct UpdateCronRequest: Encodable, Sendable {
  public var name: String?
  public var enabled: Bool?
  public var schedule: String?
  public var timezone: String?
  public var payload: CronPayload?
  public var notifyPolicy: CronNotifyPolicy?
  public var notifierName: NullableField<String>
  public var notifyGroup: NullableField<String>
  public var hideFromSessions: Bool?

  public init(
    name: String? = nil,
    enabled: Bool? = nil,
    schedule: String? = nil,
    timezone: String? = nil,
    payload: CronPayload? = nil,
    notifyPolicy: CronNotifyPolicy? = nil,
    notifierName: NullableField<String> = .unchanged,
    notifyGroup: NullableField<String> = .unchanged,
    hideFromSessions: Bool? = nil
  ) {
    self.name = name
    self.enabled = enabled
    self.schedule = schedule
    self.timezone = timezone
    self.payload = payload
    self.notifyPolicy = notifyPolicy
    self.notifierName = notifierName
    self.notifyGroup = notifyGroup
    self.hideFromSessions = hideFromSessions
  }

  enum CodingKeys: String, CodingKey {
    case name, enabled, schedule, timezone, payload
    case notifyPolicy = "notify_policy"
    case notifierName = "notifier_name"
    case notifyGroup = "notify_group"
    case hideFromSessions = "hide_from_sessions"
  }

  public func encode(to encoder: Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    try container.encodeIfPresent(name, forKey: .name)
    try container.encodeIfPresent(enabled, forKey: .enabled)
    try container.encodeIfPresent(schedule, forKey: .schedule)
    try container.encodeIfPresent(timezone, forKey: .timezone)
    try container.encodeIfPresent(payload, forKey: .payload)
    try container.encodeIfPresent(notifyPolicy, forKey: .notifyPolicy)
    try container.encodeIfPresent(hideFromSessions, forKey: .hideFromSessions)
    switch notifierName {
    case .unchanged:
      break
    case .null:
      try container.encodeNil(forKey: .notifierName)
    case .value(let val):
      try container.encode(val, forKey: .notifierName)
    }
    switch notifyGroup {
    case .unchanged:
      break
    case .null:
      try container.encodeNil(forKey: .notifyGroup)
    case .value(let val):
      try container.encode(val, forKey: .notifyGroup)
    }
  }
}

public struct CodeLaunchRequest: Encodable, Sendable {
  public let repo: String
  public let issueNumber: Int
  /// `nil` (omitted) lets the server resolve the tier from the issue labels.
  public let tier: CodeTierPreference?
  /// Required by the server to launch an issue that already has an open PR.
  public let force: Bool

  public init(repo: String, issueNumber: Int, tier: CodeTierPreference? = nil, force: Bool = false) {
    self.repo = repo
    self.issueNumber = issueNumber
    self.tier = tier
    self.force = force
  }

  enum CodingKeys: String, CodingKey {
    case repo, tier, force
    case issueNumber = "issue_number"
  }

  public func encode(to encoder: Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    try container.encode(repo, forKey: .repo)
    try container.encode(issueNumber, forKey: .issueNumber)
    try container.encodeIfPresent(tier, forKey: .tier)
    try container.encode(force, forKey: .force)
  }
}

public struct CodeRunRequest: Encodable, Sendable {
  public let dryRun: Bool

  public init(dryRun: Bool = false) {
    self.dryRun = dryRun
  }

  enum CodingKeys: String, CodingKey {
    case dryRun = "dry_run"
  }
}

public struct CodeThreadLaunchRequest: Encodable, Sendable {
  public let repo: String
  public let title: String
  public let prompt: String
  public let tier: CodeTier
  public let baseRef: String?
  public let skills: [String]
  public let dryRun: Bool

  public init(
    repo: String,
    title: String,
    prompt: String,
    tier: CodeTier = .low,
    baseRef: String? = nil,
    skills: [String] = [],
    dryRun: Bool = false
  ) {
    self.repo = repo
    self.title = title
    self.prompt = prompt
    self.tier = tier
    self.baseRef = baseRef
    self.skills = skills
    self.dryRun = dryRun
  }

  enum CodingKeys: String, CodingKey {
    case repo, title, prompt, tier, skills
    case baseRef = "base_ref"
    case dryRun = "dry_run"
  }

  public func encode(to encoder: Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    try container.encode(repo, forKey: .repo)
    try container.encode(title, forKey: .title)
    try container.encode(prompt, forKey: .prompt)
    try container.encode(tier, forKey: .tier)
    if let baseRef, !baseRef.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
      try container.encode(baseRef, forKey: .baseRef)
    }
    if !skills.isEmpty {
      try container.encode(skills, forKey: .skills)
    }
    try container.encode(dryRun, forKey: .dryRun)
  }
}

/// Tests the given integrations, or the ones saved in `config.yaml` when omitted.
public struct CodeTestRequest: Encodable, Sendable {
  public let t3Code: T3CodeIntegrationConfig?
  public let github: GitHubIntegrationConfig?

  public init(t3Code: T3CodeIntegrationConfig? = nil, github: GitHubIntegrationConfig? = nil) {
    self.t3Code = t3Code
    self.github = github
  }

  enum CodingKeys: String, CodingKey {
    case t3Code = "t3_code"
    case github
  }
}

public func formatNetworkError(_ error: Error) -> String {
  if let apiError = error as? APIClientError {
    return apiError.message
  }
  let raw = error.localizedDescription.isEmpty ? String(describing: error) : error.localizedDescription
  if let regex = try? NSRegularExpression(pattern: #"NSLocalizedDescription=([^,}]+)"#),
    let match = regex.firstMatch(in: raw, range: NSRange(raw.startIndex..., in: raw)),
    let range = Range(match.range(at: 1), in: raw)
  {
    return String(raw[range]).trimmingCharacters(in: .whitespacesAndNewlines)
  }
  let firstLine =
    raw.split(separator: "\n", maxSplits: 1, omittingEmptySubsequences: false).first.map(String.init) ?? raw
  if firstLine.count > 120 {
    return "\(firstLine.prefix(117))…"
  }
  return firstLine
}

public final class ZhermexAPIClient: Sendable {
  public static let shared = ZhermexAPIClient()

  private let settings: SettingsStore
  private let session: URLSession
  private let unauthorizedBox = UnauthorizedHandlerBox()

  public init(settings: SettingsStore = .shared, session: URLSession = .shared) {
    self.settings = settings
    self.session = session
  }

  public func setUnauthorizedHandler(_ handler: (@Sendable () -> Void)?) {
    unauthorizedBox.set(handler)
  }

  public func reportUnauthorized() {
    unauthorizedBox.invoke()
  }

  // MARK: - Health & Usage

  public func health(serverUrl: String? = nil) async throws -> HealthResponse {
    try await request(
      path: "/health",
      baseUrl: serverUrl,
      auth: .none,
      profile: .none
    )
  }

  public func healthDetails(profileSlug: String? = nil) async throws -> HealthDetailsResponse {
    try await request(path: "/health/details", profile: profileOverride(profileSlug))
  }

  public func usageStats(days: Int = 30, profileSlug: String? = nil) async throws -> UsageStatsResponse {
    try await request(path: "/stats?days=\(days)", profile: profileOverride(profileSlug))
  }

  // MARK: - Auth & Profiles

  public func authStatus(serverUrl: String? = nil, token: String? = nil) async throws -> AuthStatusResponse {
    let auth: AuthOverride = token.map { .bearer($0) } ?? .stored
    return try await authStatus(serverUrl: serverUrl, auth: auth)
  }

  public func authStatus(serverUrl: String? = nil, auth: AuthOverride) async throws -> AuthStatusResponse {
    try await request(path: "/auth/status", baseUrl: serverUrl, auth: auth)
  }

  public func me(serverUrl: String? = nil, token: String? = nil) async throws -> AuthMeResponse {
    let auth: AuthOverride = token.map { .bearer($0) } ?? .stored
    return try await me(serverUrl: serverUrl, auth: auth)
  }

  public func me(serverUrl: String? = nil, auth: AuthOverride) async throws -> AuthMeResponse {
    try await request(path: "/auth/me", baseUrl: serverUrl, auth: auth)
  }

  public func login(
    username: String,
    password: String,
    label: String? = nil,
    serverUrl: String? = nil
  ) async throws -> AuthSuccessResponse {
    let body = LoginRequest(username: username, password: password, label: label)
    return try await request(
      path: "/auth/login",
      method: "POST",
      body: body,
      baseUrl: serverUrl,
      auth: .none,
      profile: .none
    )
  }

  public func logout() async throws {
    try await requestVoid(path: "/auth/logout", method: "POST")
  }

  public func listProfiles(serverUrl: String? = nil, token: String? = nil) async throws -> [ProfileRecord] {
    let auth: AuthOverride = token.map { .bearer($0) } ?? .stored
    return try await listProfiles(serverUrl: serverUrl, auth: auth)
  }

  public func listProfiles(serverUrl: String? = nil, auth: AuthOverride) async throws -> [ProfileRecord] {
    try await request(path: "/profiles", baseUrl: serverUrl, auth: auth)
  }

  public func createProfile(
    slug: String,
    displayName: String,
    avatar: ProfileAvatar? = nil
  ) async throws -> ProfileRecord {
    try await request(
      path: "/profiles",
      method: "POST",
      body: CreateProfileRequest(slug: slug, displayName: displayName, avatar: avatar)
    )
  }

  public func updateProfile(
    slug: String,
    displayName: String? = nil,
    avatar: ProfileAvatarUpdate = .unchanged
  ) async throws -> ProfileRecord {
    try await request(
      path: "/profiles/\(encodePathSegment(slug))",
      method: "PATCH",
      body: UpdateProfileRequest(displayName: displayName, avatar: avatar)
    )
  }

  public func listTokens() async throws -> [AuthTokenRecord] {
    try await request(path: "/auth/tokens")
  }

  public func createToken(label: String, ttlDays: Int? = nil) async throws -> CreatedTokenResponse {
    try await request(
      path: "/auth/tokens",
      method: "POST",
      body: CreateTokenRequest(label: label, ttlDays: ttlDays)
    )
  }

  public func revokeToken(id: String) async throws {
    try await requestVoid(path: "/auth/tokens/\(encodePathSegment(id))", method: "DELETE")
  }

  // MARK: - Sessions, Messages & Queue

  public func listSessions(
    limit: Int = 50,
    includeCrons: Bool = false,
    allProfiles: Bool = false
  ) async throws -> [SessionListItem] {
    try await request(
      path: "/sessions?limit=\(limit)&include_crons=\(includeCrons)&all_profiles=\(allProfiles)"
    )
  }

  public func searchSessions(query: String, limit: Int = 20) async throws -> [SessionSearchResult] {
    try await request(path: "/sessions/search?q=\(encodeQueryValue(query))&limit=\(limit)")
  }

  public func createSession(title: String? = nil, modelOverride: String? = nil) async throws -> SessionRecord
  {
    try await request(
      path: "/sessions",
      method: "POST",
      body: CreateSessionRequest(title: title, modelOverride: modelOverride)
    )
  }

  public func getSession(id: String, profileSlug: String? = nil) async throws -> SessionDetailResponse {
    try await request(
      path: "/sessions/\(encodePathSegment(id))",
      profile: profileOverride(profileSlug)
    )
  }

  public func updateSession(
    id: String,
    title: String? = nil,
    archived: Bool? = nil,
    modelOverride: NullableField<String> = .unchanged
  ) async throws -> SessionRecord {
    try await request(
      path: "/sessions/\(encodePathSegment(id))",
      method: "PATCH",
      body: UpdateSessionRequest(title: title, archived: archived, modelOverride: modelOverride)
    )
  }

  public func deleteSession(id: String) async throws {
    try await requestVoid(path: "/sessions/\(encodePathSegment(id))", method: "DELETE")
  }

  public func compactSession(id: String) async throws -> CompactSessionResponse {
    try await request(path: "/sessions/\(encodePathSegment(id))/compact", method: "POST")
  }

  public func sendMessage(
    sessionId: String,
    content: MessageContentPayload,
    queue: Bool? = nil,
    skills: [String]? = nil
  ) async throws -> SendMessageResponse {
    try await request(
      path: "/sessions/\(encodePathSegment(sessionId))/messages",
      method: "POST",
      body: SendMessageBody(content: content, queue: queue, skills: skills)
    )
  }

  public func steerSession(
    sessionId: String,
    content: MessageContentPayload
  ) async throws -> SteerResponse {
    try await request(
      path: "/sessions/\(encodePathSegment(sessionId))/steer",
      method: "POST",
      body: SendMessageBody(content: content, queue: nil, skills: nil)
    )
  }

  public func getSessionQueue(sessionId: String) async throws -> [QueuedMessageRecord] {
    try await request(path: "/sessions/\(encodePathSegment(sessionId))/queue")
  }

  public func deleteQueuedMessage(sessionId: String, messageId: String) async throws {
    try await requestVoid(
      path: "/sessions/\(encodePathSegment(sessionId))/queue/\(encodePathSegment(messageId))",
      method: "DELETE"
    )
  }

  public func reorderQueuedMessage(
    sessionId: String,
    messageId: String,
    position: Int
  ) async throws -> [QueuedMessageRecord] {
    try await request(
      path: "/sessions/\(encodePathSegment(sessionId))/queue/\(encodePathSegment(messageId))",
      method: "PATCH",
      body: ReorderQueueRequest(position: position)
    )
  }

  public func drainSessionQueue(sessionId: String) async throws -> QueueDrainResponse {
    try await request(path: "/sessions/\(encodePathSegment(sessionId))/queue", method: "POST")
  }

  public func cancelRun(runId: String) async throws -> CancelRunResponse {
    try await request(path: "/runs/\(encodePathSegment(runId))/cancel", method: "POST")
  }

  public func submitRunSecret(
    runId: String,
    requestId: String,
    value: String? = nil,
    cancel: Bool = false
  ) async throws -> SubmitRunSecretResponse {
    try await request(
      path: "/runs/\(encodePathSegment(runId))/secrets/\(encodePathSegment(requestId))",
      method: "POST",
      body: SubmitRunSecretRequest(value: value, cancel: cancel)
    )
  }

  // MARK: - Config, Providers, Notify, Memory, Skills, MCP

  public func getConfig(profileSlug: String? = nil) async throws -> ConfigFullResponse {
    try await request(path: "/config", profile: profileOverride(profileSlug))
  }

  public func putConfigYaml(
    scope: ConfigScope,
    yaml: String,
    profileSlug: String? = nil
  ) async throws -> ConfigFullResponse {
    try await request(
      path: "/config",
      method: "PUT",
      body: PutConfigYamlRequest(scope: scope, yaml: yaml),
      profile: profileOverride(profileSlug)
    )
  }

  /// Replaces the whole `profile` or `global` config document with `object` (send the object
  /// from `ConfigFullResponse.profileObject` / `globalObject` with only the edited keys changed).
  public func putConfig(
    scope: ConfigScope,
    object: JSONValue,
    profileSlug: String? = nil
  ) async throws -> ConfigFullResponse {
    try await request(
      path: "/config",
      method: "PUT",
      body: PutConfigObjectRequest(scope: scope, object: object),
      profile: profileOverride(profileSlug)
    )
  }

  public func listProviderModels(provider: String) async throws -> ProviderModelsResponse {
    try await request(path: "/providers/\(encodePathSegment(provider))/models")
  }

  public func testNotify(
    notifier: String? = nil,
    title: String? = nil,
    body: String? = nil,
    profileSlug: String? = nil
  ) async throws -> TestNotifyResponse {
    try await request(
      path: "/notify/test",
      method: "POST",
      body: TestNotifyRequest(notifier: notifier, title: title, body: body),
      profile: profileOverride(profileSlug)
    )
  }

  public func listApnsDevices() async throws -> [ApnsDeviceRecord] {
    let response: ApnsDevicesResponse = try await request(path: "/devices/apns")
    return response.devices
  }

  public func registerApnsDevice(
    deviceToken: String,
    environment: ApnsEnvironment,
    pushToStartToken: String? = nil,
    label: String? = nil
  ) async throws -> ApnsDeviceRecord {
    try await request(
      path: "/devices/apns",
      method: "POST",
      body: RegisterApnsDeviceRequest(
        deviceToken: deviceToken,
        environment: environment,
        pushToStartToken: pushToStartToken,
        label: label
      )
    )
  }

  public func unregisterApnsDevice(token: String) async throws {
    try await requestVoid(
      path: "/devices/apns/\(encodePathSegment(token))",
      method: "DELETE"
    )
  }

  @discardableResult
  public func registerLiveActivityToken(
    runId: String,
    token: String,
    environment: ApnsEnvironment
  ) async throws -> LiveActivityRegistrationResponse {
    try await request(
      path: "/runs/\(encodePathSegment(runId))/live-activity",
      method: "POST",
      body: RegisterLiveActivityRequest(activityPushToken: token, environment: environment)
    )
  }

  public func getMemory(target: MemoryTarget, profileSlug: String? = nil) async throws -> MemoryResponse {
    try await request(path: "/memory/\(target.rawValue)", profile: profileOverride(profileSlug))
  }

  public func putMemory(
    target: MemoryTarget,
    content: String,
    profileSlug: String? = nil
  ) async throws -> MemoryResponse {
    try await request(
      path: "/memory/\(target.rawValue)",
      method: "PUT",
      body: PutContentRequest(content: content),
      profile: profileOverride(profileSlug)
    )
  }

  public func listSkills(profileSlug: String? = nil) async throws -> [SkillInfo] {
    try await request(path: "/skills", profile: profileOverride(profileSlug))
  }

  public func getSkill(slug: String, profileSlug: String? = nil) async throws -> SkillDetail {
    try await request(path: "/skills/\(encodePathSegment(slug))", profile: profileOverride(profileSlug))
  }

  public func putSkill(
    slug: String,
    content: String,
    profileSlug: String? = nil
  ) async throws -> SkillDetail {
    try await request(
      path: "/skills/\(encodePathSegment(slug))",
      method: "PUT",
      body: PutContentRequest(content: content),
      profile: profileOverride(profileSlug)
    )
  }

  public func deleteSkill(slug: String, profileSlug: String? = nil) async throws {
    try await requestVoid(
      path: "/skills/\(encodePathSegment(slug))",
      method: "DELETE",
      profile: profileOverride(profileSlug)
    )
  }

  public func listMcpServers(profileSlug: String? = nil) async throws -> [McpServerStatus] {
    try await request(path: "/mcp", profile: profileOverride(profileSlug))
  }

  public func reloadMcpServers(profileSlug: String? = nil) async throws -> [McpServerStatus] {
    try await request(path: "/mcp/reload", method: "POST", profile: profileOverride(profileSlug))
  }

  // MARK: - Crons

  public func listCrons() async throws -> [CronRecord] {
    try await request(path: "/crons")
  }

  public func getCron(id: String) async throws -> CronDetailResponse {
    try await request(path: "/crons/\(encodePathSegment(id))")
  }

  public func createCron(_ body: CreateCronRequest) async throws -> CronRecord {
    try await request(path: "/crons", method: "POST", body: body)
  }

  public func updateCron(id: String, _ body: UpdateCronRequest) async throws -> CronRecord {
    try await request(path: "/crons/\(encodePathSegment(id))", method: "PATCH", body: body)
  }

  public func deleteCron(id: String) async throws {
    try await requestVoid(path: "/crons/\(encodePathSegment(id))", method: "DELETE")
  }

  public func runCronNow(id: String) async throws -> TriggerCronResponse {
    try await request(path: "/crons/\(encodePathSegment(id))/run", method: "POST")
  }

  // MARK: - Code Orchestration

  public func listCodeIssues(repo: String? = nil) async throws -> CodeIssuesResponse {
    let trimmed = repo?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    let query = trimmed.isEmpty ? "" : "?repo=\(encodeQueryValue(trimmed))"
    return try await request(path: "/code/issues\(query)")
  }

  public func launchCodeIssue(_ req: CodeLaunchRequest) async throws -> CodeLaunchOutcome {
    try await request(path: "/code/launch", method: "POST", body: req)
  }

  public func listCodeThreads(repo: String? = nil, limit: Int? = nil) async throws -> [CodeThreadLaunch] {
    var parts: [String] = []
    let trimmed = repo?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    if !trimmed.isEmpty {
      parts.append("repo=\(encodeQueryValue(trimmed))")
    }
    if let limit {
      parts.append("limit=\(limit)")
    }
    let query = parts.isEmpty ? "" : "?\(parts.joined(separator: "&"))"
    return try await request(path: "/code/threads\(query)")
  }

  public func launchCodeThread(_ req: CodeThreadLaunchRequest) async throws -> CodeThreadLaunchOutcome {
    try await request(path: "/code/threads", method: "POST", body: req)
  }

  public func listCodeSkills(repo: String? = nil, tier: CodeTier? = nil) async throws -> [WorkerSkillInfo] {
    var parts: [String] = []
    let trimmed = repo?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    if !trimmed.isEmpty {
      parts.append("repo=\(encodeQueryValue(trimmed))")
    }
    if let tier {
      parts.append("tier=\(encodeQueryValue(tier.rawValue))")
    }
    let query = parts.isEmpty ? "" : "?\(parts.joined(separator: "&"))"
    return try await request(path: "/code/skills\(query)")
  }

  public func runCodeCycle(_ req: CodeRunRequest) async throws -> CodeCycleReport {
    try await request(path: "/code/run", method: "POST", body: req)
  }

  public func testCodeConnections(_ req: CodeTestRequest) async throws -> CodeTestResult {
    try await request(path: "/code/test", method: "POST", body: req)
  }

  // MARK: - Attachments

  public func uploadAttachment(
    data: Data,
    filename: String,
    mimeType: String,
    sessionId: String? = nil
  ) async throws -> AttachmentUploadResponse {
    let base = normalizeServerUrl(settings.getServerUrl())
    guard let url = URL(string: "\(base)/api/v1/attachments") else {
      throw APIClientError(status: 0, message: "Invalid server URL")
    }

    let boundary = "Boundary-\(UUID().uuidString)"
    let resolvedToken = resolveToken(.stored)
    let resolvedProfile = resolveProfile(.stored)

    var urlRequest = URLRequest(url: url)
    urlRequest.httpMethod = "POST"
    urlRequest.setValue("application/json", forHTTPHeaderField: "Accept")
    urlRequest.setValue("multipart/form-data; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
    if let resolvedToken {
      urlRequest.setValue("Bearer \(resolvedToken)", forHTTPHeaderField: "Authorization")
    }
    if let resolvedProfile {
      urlRequest.setValue(resolvedProfile, forHTTPHeaderField: "X-Zhermex-Profile")
    }

    let safeFilename =
      filename
      .replacingOccurrences(of: "\"", with: "_")
      .replacingOccurrences(of: "\r", with: "")
      .replacingOccurrences(of: "\n", with: "")
    let resolvedMime =
      mimeType.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
      ? "application/octet-stream"
      : mimeType

    var body = Data()
    body.appendString("--\(boundary)\r\n")
    body.appendString("Content-Disposition: form-data; name=\"file\"; filename=\"\(safeFilename)\"\r\n")
    body.appendString("Content-Type: \(resolvedMime)\r\n\r\n")
    body.append(data)
    body.appendString("\r\n")

    if let sessionId, !sessionId.isEmpty {
      body.appendString("--\(boundary)\r\n")
      body.appendString("Content-Disposition: form-data; name=\"session_id\"\r\n\r\n")
      body.appendString(sessionId)
      body.appendString("\r\n")
    }

    body.appendString("--\(boundary)--\r\n")
    urlRequest.httpBody = body

    let (responseData, response) = try await session.data(for: urlRequest)
    guard let http = response as? HTTPURLResponse else {
      throw APIClientError(status: 0, message: "Invalid server response")
    }
    guard (200..<300).contains(http.statusCode) else {
      if http.statusCode == 401, resolvedToken != nil {
        reportUnauthorized()
      }
      throw APIClientError(
        status: http.statusCode,
        message: extractErrorMessage(from: responseData, fallback: "Upload failed (HTTP \(http.statusCode))")
      )
    }
    return try JSONDecoder().decode(AttachmentUploadResponse.self, from: responseData)
  }

  public func uploadAttachment(
    fileURL: URL,
    filename: String? = nil,
    mimeType: String? = nil,
    sessionId: String? = nil
  ) async throws -> AttachmentUploadResponse {
    let data = try Data(contentsOf: fileURL)
    let resolvedFilename = filename ?? fileURL.lastPathComponent
    let resolvedMime = mimeType ?? "application/octet-stream"
    return try await uploadAttachment(
      data: data,
      filename: resolvedFilename,
      mimeType: resolvedMime,
      sessionId: sessionId
    )
  }

  public func deleteAttachment(id: String) async throws {
    try await requestVoid(path: "/attachments/\(encodePathSegment(id))", method: "DELETE")
  }

  public func fetchAttachmentData(id: String) async throws -> Data {
    let base = normalizeServerUrl(settings.getServerUrl())
    guard let url = URL(string: "\(base)/api/v1/attachments/\(encodePathSegment(id))") else {
      throw APIClientError(status: 0, message: "Invalid server URL")
    }

    let resolvedToken = resolveToken(.stored)
    let resolvedProfile = resolveProfile(.stored)

    var urlRequest = URLRequest(url: url)
    urlRequest.httpMethod = "GET"
    if let resolvedToken {
      urlRequest.setValue("Bearer \(resolvedToken)", forHTTPHeaderField: "Authorization")
    }
    if let resolvedProfile {
      urlRequest.setValue(resolvedProfile, forHTTPHeaderField: "X-Zhermex-Profile")
    }

    let (data, response) = try await session.data(for: urlRequest)
    guard let http = response as? HTTPURLResponse else {
      throw APIClientError(status: 0, message: "Invalid server response")
    }
    guard (200..<300).contains(http.statusCode) else {
      if http.statusCode == 401, resolvedToken != nil {
        reportUnauthorized()
      }
      throw APIClientError(
        status: http.statusCode,
        message: "Failed to load attachment (HTTP \(http.statusCode))"
      )
    }
    return data
  }

  // MARK: - Core Request Helpers

  private func request<Response: Decodable>(
    path: String,
    method: String = "GET",
    baseUrl: String? = nil,
    auth: AuthOverride = .stored,
    profile: ProfileOverride = .stored
  ) async throws -> Response {
    let (data, _) = try await performRequest(
      path: path,
      method: method,
      encodedBody: nil,
      baseUrl: baseUrl,
      auth: auth,
      profile: profile
    )
    return try JSONDecoder().decode(Response.self, from: data)
  }

  private func request<Body: Encodable, Response: Decodable>(
    path: String,
    method: String = "GET",
    body: Body,
    baseUrl: String? = nil,
    auth: AuthOverride = .stored,
    profile: ProfileOverride = .stored
  ) async throws -> Response {
    let encodedBody = try JSONEncoder().encode(body)
    let (data, _) = try await performRequest(
      path: path,
      method: method,
      encodedBody: encodedBody,
      baseUrl: baseUrl,
      auth: auth,
      profile: profile
    )
    return try JSONDecoder().decode(Response.self, from: data)
  }

  private func requestVoid(
    path: String,
    method: String = "GET",
    baseUrl: String? = nil,
    auth: AuthOverride = .stored,
    profile: ProfileOverride = .stored
  ) async throws {
    _ = try await performRequest(
      path: path,
      method: method,
      encodedBody: nil,
      baseUrl: baseUrl,
      auth: auth,
      profile: profile
    )
  }

  private func performRequest(
    path: String,
    method: String,
    encodedBody: Data?,
    baseUrl: String?,
    auth: AuthOverride,
    profile: ProfileOverride
  ) async throws -> (Data, HTTPURLResponse) {
    let base = normalizeServerUrl(baseUrl ?? settings.getServerUrl())
    guard let url = URL(string: "\(base)/api/v1\(path)") else {
      throw APIClientError(status: 0, message: "Invalid server URL")
    }

    let resolvedToken = resolveToken(auth)
    let resolvedProfile = resolveProfile(profile)

    var urlRequest = URLRequest(url: url)
    urlRequest.httpMethod = method
    urlRequest.setValue("application/json", forHTTPHeaderField: "Accept")
    if let encodedBody {
      urlRequest.setValue("application/json", forHTTPHeaderField: "Content-Type")
      urlRequest.httpBody = encodedBody
    }
    if let resolvedToken {
      urlRequest.setValue("Bearer \(resolvedToken)", forHTTPHeaderField: "Authorization")
    }
    if let resolvedProfile {
      urlRequest.setValue(resolvedProfile, forHTTPHeaderField: "X-Zhermex-Profile")
    }

    let (data, response) = try await session.data(for: urlRequest)
    guard let http = response as? HTTPURLResponse else {
      throw APIClientError(status: 0, message: "Invalid server response")
    }

    if http.statusCode == 204 {
      return (Data(), http)
    }

    guard (200..<300).contains(http.statusCode) else {
      if http.statusCode == 401, resolvedToken != nil {
        reportUnauthorized()
      }
      throw APIClientError(
        status: http.statusCode,
        message: extractErrorMessage(from: data, fallback: "Request failed (HTTP \(http.statusCode))")
      )
    }

    return (data, http)
  }

  private func resolveToken(_ auth: AuthOverride) -> String? {
    let raw: String? =
      switch auth {
      case .stored: settings.getToken()
      case .none: nil
      case .bearer(let token): token
      }
    guard let raw, !raw.isEmpty else {
      return nil
    }
    return raw
  }

  private func profileOverride(_ profileSlug: String?) -> ProfileOverride {
    if let profileSlug, !profileSlug.isEmpty {
      return .slug(profileSlug)
    }
    return .stored
  }

  private func resolveProfile(_ profile: ProfileOverride) -> String? {
    let raw: String? =
      switch profile {
      case .stored: settings.getProfileSlug()
      case .none: nil
      case .slug(let slug): slug
      }
    guard let raw, !raw.isEmpty else {
      return nil
    }
    return raw
  }

  private func extractErrorMessage(from data: Data, fallback: String) -> String {
    guard !data.isEmpty,
      let decoded = try? JSONDecoder().decode(ErrorEnvelope.self, from: data),
      !decoded.error.isEmpty
    else {
      return fallback
    }
    return decoded.error
  }

  private func encodePathSegment(_ value: String) -> String {
    value.addingPercentEncoding(withAllowedCharacters: Self.uriComponentAllowed) ?? value
  }

  private func encodeQueryValue(_ value: String) -> String {
    value.addingPercentEncoding(withAllowedCharacters: Self.uriComponentAllowed) ?? value
  }

  private static let uriComponentAllowed = CharacterSet.alphanumerics.union(
    CharacterSet(charactersIn: "-._~")
  )
}

// MARK: - Private Request/Response Helpers

private final class UnauthorizedHandlerBox: @unchecked Sendable {
  private let lock = NSLock()
  private var handler: (@Sendable () -> Void)?

  func set(_ newHandler: (@Sendable () -> Void)?) {
    lock.lock()
    handler = newHandler
    lock.unlock()
  }

  func invoke() {
    lock.lock()
    let current = handler
    lock.unlock()
    current?()
  }
}

private struct ErrorEnvelope: Decodable {
  let error: String
}

private struct LoginRequest: Encodable {
  let username: String
  let password: String
  let label: String?
}

private struct CreateProfileRequest: Encodable {
  let slug: String
  let displayName: String
  let avatar: ProfileAvatar?

  enum CodingKeys: String, CodingKey {
    case slug
    case displayName = "display_name"
    case avatar
  }
}

private struct CreateTokenRequest: Encodable {
  let label: String
  let ttlDays: Int?

  enum CodingKeys: String, CodingKey {
    case label
    case ttlDays = "ttl_days"
  }
}

private struct CreateSessionRequest: Encodable {
  let title: String?
  let modelOverride: String?

  enum CodingKeys: String, CodingKey {
    case title
    case modelOverride = "model_override"
  }
}

private struct UpdateSessionRequest: Encodable {
  let title: String?
  let archived: Bool?
  let modelOverride: NullableField<String>

  enum CodingKeys: String, CodingKey {
    case title, archived
    case modelOverride = "model_override"
  }

  func encode(to encoder: Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    try container.encodeIfPresent(title, forKey: .title)
    try container.encodeIfPresent(archived, forKey: .archived)
    switch modelOverride {
    case .unchanged:
      break
    case .null:
      try container.encodeNil(forKey: .modelOverride)
    case .value(let val):
      try container.encode(val, forKey: .modelOverride)
    }
  }
}

private struct SendMessageBody: Encodable {
  let content: MessageContentPayload
  let queue: Bool?
  let skills: [String]?

  enum CodingKeys: String, CodingKey {
    case content, parts, queue, skills
  }

  func encode(to encoder: Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    switch content {
    case .text(let text):
      try container.encode(text, forKey: .content)
    case .parts(let parts):
      try container.encode(parts, forKey: .parts)
    }
    try container.encodeIfPresent(queue, forKey: .queue)
    if let skills, !skills.isEmpty {
      try container.encode(skills, forKey: .skills)
    }
  }
}

private struct ReorderQueueRequest: Encodable {
  let position: Int
}

private struct PutConfigYamlRequest: Encodable {
  let scope: ConfigScope
  let yaml: String
}

// Internal (not private) so tests can assert the wire shape through `@testable import`.
struct PutConfigObjectRequest: Encodable {
  let scope: ConfigScope
  let object: JSONValue

  func encode(to encoder: Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    try container.encode(scope, forKey: .scope)
    try container.encode(object, forKey: scope == .profile ? .profile : .global)
  }

  enum CodingKeys: String, CodingKey {
    case scope, profile, global
  }
}

private struct TestNotifyRequest: Encodable {
  let notifier: String?
  let title: String?
  let body: String?
}

private struct RegisterApnsDeviceRequest: Encodable {
  let deviceToken: String
  let environment: ApnsEnvironment
  let pushToStartToken: String?
  let label: String?

  enum CodingKeys: String, CodingKey {
    case environment, label
    case deviceToken = "device_token"
    case pushToStartToken = "push_to_start_token"
  }
}

private struct RegisterLiveActivityRequest: Encodable {
  let activityPushToken: String
  let environment: ApnsEnvironment

  enum CodingKeys: String, CodingKey {
    case environment
    case activityPushToken = "activity_push_token"
  }
}

private struct PutContentRequest: Encodable {
  let content: String
}

private struct SubmitRunSecretRequest: Encodable {
  let value: String?
  let cancel: Bool
}

extension Data {
  fileprivate mutating func appendString(_ string: String) {
    if let data = string.data(using: .utf8) {
      append(data)
    }
  }
}
