export interface HealthResponse {
  status: string
  version: string
}

export interface UserRecord {
  id: string
  username: string
  role: "admin" | "user"
  default_profile_id: string
  created_at: string
}

export interface ProfileAvatar {
  bot: string
  color?: string
  shading?: "fabric" | "plastic" | "crisp" | "smooth" | "flat"
  hat?: "none" | "beret" | "beanie" | "party" | "crown"
  glasses?: "none" | "round" | "square" | "shades"
  headphones?: boolean
  bow_tie?: boolean
  face?: "eyes" | "mouth"
}

export interface ProfileRecord {
  id: string
  owner_user_id: string
  slug: string
  display_name: string
  enabled: boolean
  created_at: string
  avatar?: ProfileAvatar | null
}

export interface AuthTokenRecord {
  id: string
  user_id: string
  label: string
  expires_at: string | null
  last_used_at: string | null
  created_at: string
}

export interface CreatedTokenResponse {
  record: AuthTokenRecord
  token: string
}

export interface AuthStatusResponse {
  needs_setup: boolean
  authenticated: boolean
  user: UserRecord | null
  active_profile: ProfileRecord | null
  code_enabled?: boolean
  code_enabled_by_profile?: Record<string, boolean>
}

export interface AuthSuccessResponse {
  token: string
  user: UserRecord
  active_profile: ProfileRecord
}

export interface SessionRecord {
  id: string
  title: string
  source: string
  cron_id: string | null
  model_override: string | null
  archived: boolean
  summary: string | null
  summary_through_message_id: string | null
  created_at: string
  updated_at: string
}

export type RunActivity = "thinking" | "searching" | "working" | "responding" | "compacting"

export interface SessionListItem extends SessionRecord {
  is_running: boolean
  activity?: RunActivity | null
  /** Owning profile, when listed across profiles. */
  profile_slug?: string
}

export interface SessionSearchResult {
  session_id: string
  session_title: string
  message_id: string
  snippet: string
}

export type MessageRole = "system" | "user" | "assistant" | "tool"

export type ContentPart =
  | { type: "text"; text: string }
  | { type: "thinking"; text: string }
  | { type: "image_url"; url: string }
  | { type: "embed_url"; url: string }
  | { type: "attachment"; id: string; filename: string; mime_type: string; size_bytes: number }
  | { type: "tool_call"; id: string; name: string; arguments: unknown }
  | { type: "tool_result"; tool_call_id: string; content: string; is_error: boolean }

export interface TokenUsage {
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
  /** OpenAI `prompt_tokens_details.cached_tokens`. Older servers omit it. */
  cached_tokens?: number
  /** Anthropic / OpenRouter `cache_read_input_tokens`. Older servers omit it. */
  cache_read_input_tokens?: number
  cache_read_tokens?: number
  /** Anthropic / OpenRouter `cache_creation_input_tokens`. Older servers omit it. */
  cache_creation_input_tokens?: number
}

export interface MessageRecord {
  id: string
  session_id: string
  run_id: string | null
  role: MessageRole
  parts: ContentPart[]
  usage: TokenUsage | null
  created_at: string
}

export interface RunRecord {
  id: string
  session_id: string
  status: string
  started_at: string
  finished_at: string | null
  error: string | null
  last_seq: number
  /** First event seq of this run (newer servers only). */
  start_seq?: number
  model_used: string | null
  usage: TokenUsage | null
  ttft_ms?: number | null
  turns_count?: number
  /** Wall-clock turn duration (server-persisted, or derived for older runs). */
  duration_ms?: number | null
}

export interface SessionCompactionRecord {
  id: string
  session_id: string
  after_message_id: string
  through_message_id: string
  compacted_messages: number
  summary_chars: number
  mode: string
  created_at: string
}

export interface PendingSecretRequest {
  request_id: string
  label: string
  description: string
  name: string
  created_at: string
}

export type SecretResolutionStatus = "provided" | "cancelled" | "timeout"

export interface SubmitRunSecretResponse {
  request_id: string
  name: string
  status: SecretResolutionStatus
}

export type SecretsProviderKind = "none" | "builtin" | "openbao"

export interface SecretsToolConfig {
  provider: SecretsProviderKind
  key?: string | null
  url: string
  token: string
  mount: string
  path_prefix: string
  namespace?: string | null
}

export interface SecretMetadata {
  name: string
  description?: string | null
  created_at?: string | null
  updated_at?: string | null
}

export interface SecretsListResponse {
  provider: SecretsProviderKind
  configured: boolean
  secrets: SecretMetadata[]
  error?: string | null
}

export interface SessionDetailResponse {
  session: SessionRecord
  /** Owning profile. Older servers omit it. */
  profile_slug?: string
  /** Active-context token estimate (server-side). Older servers omit it. */
  estimated_context_tokens?: number
  messages: MessageRecord[]
  active_run: RunRecord | null
  /** Every run (turn) of the session, oldest first. Older servers omit it. */
  runs?: RunRecord[]
  /** Compaction checkpoints recorded on this session, oldest first. */
  compactions?: SessionCompactionRecord[]
  latest_seq: number
  /** Active `request_secret` prompts awaiting user input for the active run. */
  pending_secrets?: PendingSecretRequest[]
}

export interface SendMessageResponse {
  run_id: string
  message_id: string
  queued?: boolean
  position?: number
}

export interface SteerResponse {
  run_id: string
  message_id: string
}

export interface QueuedMessageRecord {
  id: string
  session_id: string
  position: number
  parts: ContentPart[]
  created_at: string
}

export interface QueueDrainResponse {
  drained: boolean
  run_id?: string | null
}

export type MemoryTarget = "memory" | "user" | "soul"

export interface MemoryResponse {
  target: MemoryTarget
  content: string
  chars: number
  recommended_chars: number
}

export interface SkillInfo {
  slug: string
  name: string
  description: string
  category: string | null
}

export interface SkillDetail {
  slug: string
  name: string
  description: string
  category: string | null
  content: string
  files: string[]
}

export type RevisionKind = "memory" | "skill"
export type RevisionSource = "manual" | "requested" | "proactive" | "restore"
export type RevisionAction = "created" | "updated" | "deleted" | "restored"

export interface ContentRevisionMeta {
  id: string
  kind: RevisionKind
  target: string
  action: RevisionAction
  actor: string
  source: string
  session_id: string | null
  run_id: string | null
  size_bytes: number
  files_count: number
  created_at: string
}

export interface RevisionFileView {
  path: string
  content: string
}

export interface RevisionDetailResponse {
  meta: ContentRevisionMeta
  files: RevisionFileView[]
}

export type RevisionDiffCompare = "previous" | "current"

export interface RevisionDiffFile {
  path: string
  status: "added" | "removed" | "modified"
  diff: string
}

export interface RevisionDiffResponse {
  meta: ContentRevisionMeta
  files: RevisionDiffFile[]
}

export type LogFormat = "compact" | "json"

export interface ServerConfig {
  bind: string
  public_url?: string | null
  cookie_secure: boolean
  session_ttl_days: number
  log_format: LogFormat
}

export type PromptCachingMode = "auto" | "enabled" | "disabled"

export interface PromptCachingConfig {
  prompt_cache_key?: PromptCachingMode
  cache_control?: PromptCachingMode
}

export interface ProviderConfig {
  kind: "openai_compat"
  base_url: string
  api_key: string
  default_headers: Record<string, string>
  prompt_caching?: PromptCachingConfig
}

export type NotifierKind = "webhook" | "apns"

export type NotifierLinkMode = "web" | "app" | "none"

export interface ApnsConfig {
  team_id: string
  key_id: string
  bundle_id: string
  private_key: string
  sandbox?: boolean | null
}

export interface NotifierConfig {
  kind: NotifierKind
  method: string
  url: string
  headers: Record<string, string>
  body_template: string | null
  link_mode?: NotifierLinkMode
  apns?: ApnsConfig | null
}

export type OtlpProtocol = "http_protobuf" | "grpc"

export interface OtlpConfig {
  enabled: boolean
  endpoint: string
  protocol: OtlpProtocol
  service_name: string
  headers: Record<string, string>
  capture_content: boolean
}

export interface ModelPricing {
  input_per_million_usd: number
  output_per_million_usd: number
}

export interface ObservabilityConfig {
  otlp: OtlpConfig
  model_pricing: Record<string, ModelPricing>
}

export interface UploadsConfig {
  max_file_bytes: number
  max_files_per_message: number
  max_message_total_bytes: number
  max_inline_text_bytes: number
  max_inline_total_bytes: number
}

export const DEFAULT_UPLOADS_CONFIG: UploadsConfig = {
  max_file_bytes: 10 * 1024 * 1024, // 10 MiB
  max_files_per_message: 10,
  max_message_total_bytes: 25 * 1024 * 1024, // 25 MiB
  max_inline_text_bytes: 32 * 1024, // 32 KiB
  max_inline_total_bytes: 64 * 1024, // 64 KiB
}

export interface AttachmentRecord {
  id: string
  filename: string
  mime_type: string
  size_bytes: number
  is_image: boolean
  created_at: string
  url: string
}

export interface RetentionConfig {
  enabled: boolean
  archived_sessions_days: number | null
  inactive_sessions_days: number | null
  run_events_days: number | null
  vacuum: boolean
}

export interface StorageConfig {
  auto_vacuum_migrate: boolean
  retention: RetentionConfig
}

export const DEFAULT_STORAGE_CONFIG: StorageConfig = {
  auto_vacuum_migrate: true,
  retention: {
    enabled: false,
    archived_sessions_days: null,
    inactive_sessions_days: null,
    run_events_days: null,
    vacuum: false,
  },
}

export interface T3CodeIntegrationConfig {
  url: string
  public_url: string
  thread_url_template?: string | null
  token: string
}

export interface GitHubIntegrationConfig {
  token: string
}

export interface IntegrationsConfig {
  t3_code: T3CodeIntegrationConfig
  github: GitHubIntegrationConfig
}

export interface GlobalConfig {
  server: ServerConfig
  providers: Record<string, ProviderConfig>
  notifiers: Record<string, NotifierConfig>
  observability: ObservabilityConfig
  uploads?: UploadsConfig
  storage?: StorageConfig
  integrations?: IntegrationsConfig
}

export interface UsageTotals {
  runs_total: number
  runs_completed: number
  runs_failed: number
  runs_cancelled: number
  turns_total: number
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
  cached_tokens?: number
  cache_read_input_tokens?: number
  cache_read_tokens?: number
  cache_creation_input_tokens?: number
  cache_hit_rate?: number | null
  avg_ttft_ms: number | null
  avg_duration_ms: number | null
  estimated_cost_usd: number | null
}

export interface SourceBucket {
  runs: number
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
  cached_tokens?: number
  cache_read_input_tokens?: number
  cache_read_tokens?: number
  cache_creation_input_tokens?: number
  cache_hit_rate?: number | null
  estimated_cost_usd: number | null
}

export interface SourceSplitStats {
  chat: SourceBucket
  cron: SourceBucket
}

export interface DailyUsagePoint {
  date: string
  runs: number
  chat_runs: number
  cron_runs: number
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
  cached_tokens?: number
  cache_read_input_tokens?: number
  cache_read_tokens?: number
  cache_creation_input_tokens?: number
  cache_hit_rate?: number | null
  estimated_cost_usd: number | null
}

export interface ModelUsageStat {
  model: string
  runs: number
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
  cached_tokens?: number
  cache_read_input_tokens?: number
  cache_read_tokens?: number
  cache_creation_input_tokens?: number
  cache_hit_rate?: number | null
  avg_ttft_ms: number | null
  avg_duration_ms: number | null
  estimated_cost_usd: number | null
}

export interface ToolUsageStat {
  tool_name: string
  mcp_server: string | null
  calls: number
  errors: number
  error_rate: number
  avg_duration_ms: number
  max_duration_ms: number
}

export interface McpServerUsageStat {
  server: string
  calls: number
  errors: number
  error_rate: number
  avg_duration_ms: number
}

export interface UsageStatsResponse {
  profile: string
  from: string
  to: string
  totals: UsageTotals
  by_source: SourceSplitStats
  daily: DailyUsagePoint[]
  by_model: ModelUsageStat[]
  tools: ToolUsageStat[]
  mcp_servers: McpServerUsageStat[]
}

export interface ActiveRunsHealth {
  profile_count: number
  total_count: number
  active_session_ids: string[]
}

export interface McpServerHealthItem {
  name: string
  enabled: boolean
  connected: boolean
  tools_count: number
  error: string | null
}

export interface McpHealthSummary {
  total: number
  enabled: number
  connected: number
  failed: number
  servers: McpServerHealthItem[]
}

export interface StorageHealthSummary {
  global_db_bytes: number
  profile_db_bytes: number
  profile_sessions_count: number
  profile_messages_count: number
  profile_runs_count: number
  run_events_count?: number
  freelist_pages?: number
  free_bytes?: number
}

export interface ScheduledCronItem {
  id: string
  name: string
  kind: CronKind
  schedule: string
  timezone: string
  next_run_at: string
  last_status: string | null
}

export interface CronsHealthSummary {
  total: number
  enabled: number
  running: number
  next_scheduled: ScheduledCronItem[]
}

export interface ObservabilityHealthSummary {
  log_format: LogFormat
  otlp_enabled: boolean
  otlp_protocol: OtlpProtocol
  otlp_service_name: string
  otlp_capture_content: boolean
}

export interface HealthDetailsResponse {
  status: string
  version: string
  uptime_secs: number
  profile: string
  active_runs: ActiveRunsHealth
  mcp: McpHealthSummary
  storage: StorageHealthSummary
  crons: CronsHealthSummary
  observability: ObservabilityHealthSummary
}

export interface ModelConfig {
  provider: string
  name: string
  temperature: number | null
  max_tokens: number | null
}

export interface McpServerConfig {
  transport: "stdio" | "streamable_http"
  command?: string | null
  args: string[]
  url?: string | null
  headers: Record<string, string>
  env: Record<string, string>
  enabled: boolean
}

export interface CodeRepoConfig {
  repo: string
  t3_project: string
  base_ref?: string | null
}

export interface CodeProfileConfig {
  repos: CodeRepoConfig[]
  max_per_run: number
  retry_after_days: number
  skip_labels: string[]
  tier_high_label: string
  tier_low_label: string
  models: {
    high: string
    low: string
  }
}

export interface ProfileConfig {
  model: ModelConfig
  vision_model: ModelConfig | null
  context: {
    /** Fixed compaction limit; null when percent mode is active. */
    compaction_threshold_tokens: number | null
    /** Compaction limit as % of the model window; null = fixed tokens. */
    compaction_percent: number | null
    /** Manual gauge override; null = use the provider's reported window. */
    context_window_tokens: number | null
  }
  env: Record<string, string>
  tools: {
    web_fetch: {
      provider: "builtin" | "command" | "none"
      command: string
      args: string[]
    }
    web_search: {
      provider: "none" | "builtin" | "http" | "command"
      method: string
      url: string
      headers: Record<string, string>
      body_template: string | null
      command: string
      args: string[]
    }
    secrets?: SecretsToolConfig
    max_tool_iterations?: number | null
  }
  mcp_servers: Record<string, McpServerConfig>
  notifications: {
    default_notifier: string | null
    on_long_run_secs: number | null
    on_cron_failure: boolean
  }
  code?: CodeProfileConfig
}

export interface ConfigResponse {
  profile: ProfileConfig
  global: GlobalConfig
  profile_yaml: string
  global_yaml: string
  providers: string[]
  notifiers: string[]
  code_enabled?: boolean
}

export interface ProviderModelInfo {
  id: string
  name: string | null
  owned_by: string | null
  /** Context window in tokens, when the provider exposes it. */
  context_window: number | null
  /** Whether the model accepts image inputs; null when unknown. */
  supports_vision?: boolean | null
}

export interface ProviderModelsResponse {
  provider: string
  supported: boolean
  models: ProviderModelInfo[]
  error: string | null
}

export interface TestNotifyResponse {
  sent: boolean
  notifier: string
}

export interface McpToolInfo {
  name: string
  full_name: string
  description: string
}

export interface McpServerStatus {
  name: string
  transport: "stdio" | "streamable_http"
  enabled: boolean
  connected: boolean
  tools: McpToolInfo[]
  error: string | null
}

export type CronKind = "prompt" | "script" | "code"
export type CronNotifyPolicy = "never" | "on_error" | "on_output" | "always"

export type CronPayload =
  | {
      kind: "prompt"
      prompt: string
      skills: string[]
      preflight: string | null
      model_override: string | null
    }
  | {
      kind: "script"
      command: string
      cwd: string | null
    }
  | {
      kind: "code"
      dry_run?: boolean
      max_per_run?: number | null
    }

export type CodeTier = "low" | "high"
export type TierPreference = "auto" | "low" | "high"
export type CodeIssueStatus =
  | "eligible"
  | "relaunch_due"
  | "launched"
  | "pr_open"
  | "failed"
  | "skipped"
  | "blocked"

export interface EvaluatedIssue {
  repo: string
  t3_project: string
  base_ref: string
  number: number
  title: string
  url: string
  author: string
  labels: string[]
  status: CodeIssueStatus
  status_reason: string | null
  tier: CodeTier
  model: string
  human_comments_count: number
  last_human_comment_author: string | null
  last_human_comment_at: string | null
  open_pr_number: number | null
  open_pr_url: string | null
  blocked_by: number[]
  launched_at: string | null
  launch_count: number
  environment_id: string | null
  thread_id: string | null
  thread_url: string | null
  last_error: string | null
  is_relaunch: boolean
}

export interface CodeIssuesResponse {
  issues: EvaluatedIssue[]
  repo_errors: string[]
  scanned_at: string
}

export interface CodeLaunchOutcome {
  repo: string
  issue_number: number
  issue_title: string
  issue_url: string
  t3_project: string
  tier: CodeTier
  model: string
  dry_run: boolean
  is_relaunch: boolean
  human_comments_count: number
  status: string
  environment_id: string | null
  thread_id: string | null
  thread_url: string | null
  error: string | null
}

export interface CodeCycleReport {
  dry_run: boolean
  scanned_repos: number
  launched: CodeLaunchOutcome[]
  remaining_eligible: EvaluatedIssue[]
  repo_errors: string[]
  markdown: string
}

export interface CodeThreadLaunchOutcome {
  id: string | null
  repo: string
  t3_project: string
  title: string
  prompt: string
  tier: CodeTier
  model: string
  base_ref: string
  dry_run: boolean
  status: string
  environment_id: string | null
  thread_id: string | null
  thread_url: string | null
  error: string | null
  launched_at: string | null
}

export interface CodeThreadLaunch {
  id: string
  repo: string
  t3_project: string
  title: string
  prompt: string
  status: string
  tier: CodeTier
  model: string
  base_ref: string
  environment_id: string | null
  thread_id: string | null
  thread_url: string | null
  error: string | null
  launched_at: string
  updated_at: string
}

export interface WorkerSkillInfo {
  name: string
  description: string
}

export interface CodeConnectionStatus {
  ok: boolean
  kind: string
  identity?: string | null
  detail?: string | null
  error?: string | null
}

export interface CodeTestResult {
  tracker: CodeConnectionStatus
  worker: CodeConnectionStatus
}

export interface CronRecord {
  id: string
  name: string
  enabled: boolean
  schedule: string
  timezone: string
  kind: CronKind
  payload: CronPayload
  notify_policy: CronNotifyPolicy
  notifier_name: string | null
  notify_group: string | null
  hide_from_sessions: boolean
  next_run_at: string | null
  last_run_at: string | null
  last_status: string | null
  created_at: string
  updated_at: string
}

export interface CronRunRecord {
  id: string
  cron_id: string
  run_id: string | null
  session_id: string | null
  status: string
  exit_code: number | null
  output_excerpt: string | null
  started_at: string
  finished_at: string | null
}

export interface CronDetailResponse {
  cron: CronRecord
  runs: CronRunRecord[]
  is_running: boolean
}

export type SessionEvent = {
  seq: number
  run_id: string
  session_id: string
  timestamp: string
} & (
  | { type: "run_started"; model: string }
  | { type: "thinking_delta"; delta: string }
  | { type: "text_delta"; delta: string }
  | { type: "tool_started"; tool_call_id: string; name: string; arguments: unknown }
  | { type: "tool_output"; tool_call_id: string; chunk: string }
  | {
      type: "tool_finished"
      tool_call_id: string
      content: string
      is_error: boolean
      duration_ms?: number
    }
  | { type: "message_committed"; message_id: string; role: MessageRole }
  | {
      type: "context_compacted"
      compacted_messages: number
      summary_chars: number
      after_message_id?: string
      through_message_id?: string
    }
  | {
      type: "session_updated"
      target_session_id: string
      title?: string
      archived?: boolean
      model_override?: string | null
    }
  | { type: "session_deleted"; target_session_id: string }
  | { type: "run_completed"; usage: TokenUsage | null; duration_ms?: number }
  | { type: "run_failed"; error: string }
  | { type: "run_cancelled" }
  | { type: "run_steered"; message_id: string }
  | { type: "message_queued"; message_id: string; position: number }
  | { type: "message_dequeued"; message_id: string; position: number }
  | { type: "queue_drained"; message_id: string; position: number }
  | {
      type: "secret_requested"
      request_id: string
      label: string
      description: string
      name: string
    }
  | {
      type: "secret_resolved"
      request_id: string
      name: string
      status: SecretResolutionStatus
    }
)

export interface CompactSessionResponse {
  compacted: boolean
  compacted_messages: number
  summary: string | null
  summary_through_message_id: string | null
}

const ACTIVE_PROFILE_STORAGE_KEY = "zhermex:active-profile"
const LAST_CODE_PROFILE_STORAGE_KEY = "zhermex:last-code-profile"

export function getActiveProfileSlug(): string | null {
  try {
    const val = window.localStorage.getItem(ACTIVE_PROFILE_STORAGE_KEY)?.trim()
    return val ? val : null
  } catch {
    return null
  }
}

export function setActiveProfileSlug(slug: string | null): void {
  try {
    if (slug && slug.trim()) {
      window.localStorage.setItem(ACTIVE_PROFILE_STORAGE_KEY, slug.trim())
    } else {
      window.localStorage.removeItem(ACTIVE_PROFILE_STORAGE_KEY)
    }
  } catch {
    // Ignore storage quota / private mode errors
  }
}

export function getLastCodeProfileSlug(): string | null {
  try {
    const val = window.localStorage.getItem(LAST_CODE_PROFILE_STORAGE_KEY)?.trim()
    return val ? val : null
  } catch {
    return null
  }
}

export function setLastCodeProfileSlug(slug: string | null): void {
  try {
    if (slug && slug.trim()) {
      window.localStorage.setItem(LAST_CODE_PROFILE_STORAGE_KEY, slug.trim())
    } else {
      window.localStorage.removeItem(LAST_CODE_PROFILE_STORAGE_KEY)
    }
  } catch {
    // Ignore storage quota / private mode errors
  }
}

/** Authenticated URL for <img src> / <a download> on an attachment. */
export function getAttachmentUrl(id: string): string {
  const base = `/api/v1/attachments/${encodeURIComponent(id)}`
  const profile = getActiveProfileSlug()
  return profile ? `${base}?profile=${encodeURIComponent(profile)}` : base
}

export class ApiClientError extends Error {
  status: number

  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}

async function request<T>(path: string, init?: RequestInit, profileSlug?: string): Promise<T> {
  const targetProfile = profileSlug ?? getActiveProfileSlug()
  const res = await fetch(`/api/v1${path}`, {
    credentials: "include",
    headers: {
      "Content-Type": "application/json",
      ...(targetProfile ? { "X-Zhermex-Profile": targetProfile } : {}),
    },
    ...init,
  })

  if (res.status === 204) {
    return undefined as T
  }

  const text = await res.text()
  const data = text ? JSON.parse(text) : null

  if (!res.ok) {
    throw new ApiClientError(res.status, data?.error ?? `Request failed (${res.status})`)
  }

  return data as T
}

export const api = {
  health: () => request<HealthResponse>("/health"),
  healthDetails: () => request<HealthDetailsResponse>("/health/details"),
  usageStats: (params?: { days?: number; from?: string; to?: string }) => {
    const qs = new URLSearchParams()
    if (params?.days !== undefined) qs.set("days", String(params.days))
    if (params?.from) qs.set("from", params.from)
    if (params?.to) qs.set("to", params.to)
    const suffix = qs.toString() ? `?${qs.toString()}` : ""
    return request<UsageStatsResponse>(`/stats${suffix}`)
  },
  authStatus: () => request<AuthStatusResponse>("/auth/status"),
  setup: (body: {
    username: string
    password: string
    profile_slug?: string
    profile_name?: string
  }) =>
    request<AuthSuccessResponse>("/auth/setup", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  login: (body: { username: string; password: string; label?: string }) =>
    request<AuthSuccessResponse>("/auth/login", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  logout: () => request<void>("/auth/logout", { method: "POST" }),
  listTokens: () => request<AuthTokenRecord[]>("/auth/tokens"),
  createToken: (body: { label: string; ttl_days?: number }) =>
    request<CreatedTokenResponse>("/auth/tokens", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  revokeToken: (id: string) => request<void>(`/auth/tokens/${id}`, { method: "DELETE" }),
  listProfiles: () => request<ProfileRecord[]>("/profiles"),
  createProfile: (body: { slug: string; display_name: string; avatar?: ProfileAvatar }) =>
    request<ProfileRecord>("/profiles", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  updateProfile: (slug: string, body: { display_name?: string; avatar?: ProfileAvatar | null }) =>
    request<ProfileRecord>(`/profiles/${encodeURIComponent(slug)}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),
  compactSession: (id: string) =>
    request<CompactSessionResponse>(`/sessions/${encodeURIComponent(id)}/compact`, {
      method: "POST",
    }),
  listSessions: (limit = 15, includeCrons = true, allProfiles = false) =>
    request<SessionListItem[]>(
      `/sessions?limit=${limit}&include_crons=${includeCrons}&all_profiles=${allProfiles}`,
    ),
  searchSessions: (q: string, limit = 20) =>
    request<SessionSearchResult[]>(`/sessions/search?q=${encodeURIComponent(q)}&limit=${limit}`),
  createSession: (title?: string, modelOverride?: string) =>
    request<SessionRecord>("/sessions", {
      method: "POST",
      body: JSON.stringify({ title, model_override: modelOverride }),
    }),
  getSession: (id: string) => request<SessionDetailResponse>(`/sessions/${id}`),
  updateSession: (
    id: string,
    body: { title?: string; archived?: boolean; model_override?: string },
  ) =>
    request<SessionRecord>(`/sessions/${id}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),
  deleteSession: (id: string) => request<void>(`/sessions/${id}`, { method: "DELETE" }),
  sendMessage: (
    sessionId: string,
    body: string | { content?: string; parts?: ContentPart[]; skills?: string[] },
    opts?: { queue?: boolean },
  ) =>
    request<SendMessageResponse>(`/sessions/${sessionId}/messages`, {
      method: "POST",
      body: JSON.stringify({
        ...(typeof body === "string" ? { content: body } : body),
        queue: opts?.queue,
      }),
    }),
  steerSession: (sessionId: string, body: string | { content?: string; parts?: ContentPart[] }) =>
    request<SteerResponse>(`/sessions/${sessionId}/steer`, {
      method: "POST",
      body: JSON.stringify(typeof body === "string" ? { content: body } : body),
    }),
  uploadAttachment: async (
    file: File,
    sessionId?: string,
    filename?: string,
  ): Promise<AttachmentRecord> => {
    const activeProfile = getActiveProfileSlug()
    const formData = new FormData()
    formData.append("file", file, filename || file.name || "attachment")
    if (sessionId) formData.append("session_id", sessionId)
    // Never set Content-Type manually: the browser must set the multipart boundary.
    const res = await fetch("/api/v1/attachments", {
      method: "POST",
      credentials: "include",
      headers: activeProfile ? { "X-Zhermex-Profile": activeProfile } : {},
      body: formData,
    })
    const text = await res.text()
    let data: { error?: string } | null = null
    if (text) {
      try {
        data = JSON.parse(text)
      } catch {
        data = null
      }
    }
    if (!res.ok) {
      throw new ApiClientError(res.status, data?.error ?? `Upload failed (${res.status})`)
    }
    return data as AttachmentRecord
  },
  deleteAttachment: (id: string) =>
    request<void>(`/attachments/${encodeURIComponent(id)}`, { method: "DELETE" }),
  retrySession: (sessionId: string) =>
    request<SendMessageResponse>(`/sessions/${sessionId}/retry`, { method: "POST" }),
  getSessionQueue: (sessionId: string) =>
    request<QueuedMessageRecord[]>(`/sessions/${sessionId}/queue`),
  deleteQueuedMessage: (sessionId: string, messageId: string) =>
    request<void>(`/sessions/${sessionId}/queue/${messageId}`, { method: "DELETE" }),
  reorderQueuedMessage: (sessionId: string, messageId: string, position: number) =>
    request<QueuedMessageRecord[]>(`/sessions/${sessionId}/queue/${messageId}`, {
      method: "PATCH",
      body: JSON.stringify({ position }),
    }),
  drainSessionQueue: (sessionId: string) =>
    request<QueueDrainResponse>(`/sessions/${sessionId}/queue`, { method: "POST" }),
  cancelRun: (runId: string) =>
    request<{ cancelled: boolean }>(`/runs/${runId}/cancel`, { method: "POST" }),
  submitRunSecret: (runId: string, requestId: string, body: { value?: string; cancel?: boolean }) =>
    request<SubmitRunSecretResponse>(
      `/runs/${encodeURIComponent(runId)}/secrets/${encodeURIComponent(requestId)}`,
      {
        method: "POST",
        body: JSON.stringify(body),
      },
    ),
  listSecrets: (query?: string, profileSlug?: string) => {
    const q = query?.trim()
    return request<SecretsListResponse>(
      q ? `/secrets?q=${encodeURIComponent(q)}` : "/secrets",
      undefined,
      profileSlug,
    )
  },
  putSecret: (name: string, body: { value?: string; description?: string }, profileSlug?: string) =>
    request<SecretMetadata>(
      `/secrets/${encodeURIComponent(name)}`,
      {
        method: "PUT",
        body: JSON.stringify(body),
      },
      profileSlug,
    ),
  deleteSecret: (name: string, profileSlug?: string) =>
    request<{ deleted: boolean }>(
      `/secrets/${encodeURIComponent(name)}`,
      {
        method: "DELETE",
      },
      profileSlug,
    ),
  getMemory: (target: MemoryTarget) => request<MemoryResponse>(`/memory/${target}`),
  putMemory: (target: MemoryTarget, content: string) =>
    request<MemoryResponse>(`/memory/${target}`, {
      method: "PUT",
      body: JSON.stringify({ content }),
    }),
  listSkills: () => request<SkillInfo[]>("/skills"),
  getSkill: (name: string) => request<SkillDetail>(`/skills/${encodeURIComponent(name)}`),
  putSkill: (name: string, content: string) =>
    request<SkillDetail>(`/skills/${encodeURIComponent(name)}`, {
      method: "PUT",
      body: JSON.stringify({ content }),
    }),
  deleteSkill: (name: string) =>
    request<void>(`/skills/${encodeURIComponent(name)}`, { method: "DELETE" }),
  listRevisions: (kind: RevisionKind, target: string) =>
    request<ContentRevisionMeta[]>(`/revisions?kind=${kind}&target=${encodeURIComponent(target)}`),
  listRevisionTargets: (kind: RevisionKind) => request<string[]>(`/revision-targets?kind=${kind}`),
  getRevision: (id: string) => request<RevisionDetailResponse>(`/revisions/${id}`),
  diffRevision: (id: string, compare: RevisionDiffCompare = "previous") =>
    request<RevisionDiffResponse>(`/revisions/${id}/diff?compare=${compare}`),
  restoreRevision: (id: string) =>
    request<RevisionDetailResponse>(`/revisions/${id}/restore`, { method: "POST" }),
  getConfig: () => request<ConfigResponse>("/config"),
  getConfigForProfile: (profileSlug?: string) =>
    request<ConfigResponse>("/config", undefined, profileSlug),
  putConfig: (
    body: {
      scope: "profile" | "global"
      yaml?: string
      profile?: ProfileConfig
      global?: GlobalConfig
    },
    profileSlug?: string,
  ) =>
    request<ConfigResponse>(
      "/config",
      {
        method: "PUT",
        body: JSON.stringify(body),
      },
      profileSlug,
    ),
  listProviderModels: (provider: string) =>
    request<ProviderModelsResponse>(`/providers/${encodeURIComponent(provider)}/models`),
  testNotify: (body?: { notifier?: string; title?: string; body?: string }) =>
    request<TestNotifyResponse>("/notify/test", {
      method: "POST",
      body: JSON.stringify(body ?? {}),
    }),
  listMcpServers: (profileSlug?: string) =>
    request<McpServerStatus[]>("/mcp", undefined, profileSlug),
  reloadMcpServers: (profileSlug?: string) =>
    request<McpServerStatus[]>("/mcp/reload", { method: "POST" }, profileSlug),
  listCrons: () => request<CronRecord[]>("/crons"),
  getCron: (id: string) => request<CronDetailResponse>(`/crons/${encodeURIComponent(id)}`),
  createCron: (body: {
    name: string
    enabled: boolean
    schedule: string
    timezone: string
    payload: CronPayload
    notify_policy: CronNotifyPolicy
    notifier_name?: string | null
    notify_group?: string | null
    hide_from_sessions?: boolean
  }) =>
    request<CronRecord>("/crons", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  updateCron: (
    id: string,
    body: {
      name?: string
      enabled?: boolean
      schedule?: string
      timezone?: string
      payload?: CronPayload
      notify_policy?: CronNotifyPolicy
      notifier_name?: string | null
      notify_group?: string | null
      hide_from_sessions?: boolean
    },
  ) =>
    request<CronRecord>(`/crons/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),
  deleteCron: (id: string) =>
    request<void>(`/crons/${encodeURIComponent(id)}`, { method: "DELETE" }),
  runCronNow: (id: string) =>
    request<{ triggered: boolean; cron_id: string }>(`/crons/${encodeURIComponent(id)}/run`, {
      method: "POST",
    }),
  listCodeIssues: (repo?: string) => {
    const qs = repo ? `?repo=${encodeURIComponent(repo)}` : ""
    return request<CodeIssuesResponse>(`/code/issues${qs}`)
  },
  launchCodeIssue: (body: {
    repo: string
    issue_number: number
    tier?: TierPreference
    force?: boolean
    dry_run?: boolean
  }) =>
    request<CodeLaunchOutcome>("/code/launch", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  listCodeThreads: (repo?: string, limit?: number) => {
    const params = new URLSearchParams()
    if (repo) params.set("repo", repo)
    if (limit != null) params.set("limit", String(limit))
    const qs = params.toString() ? `?${params.toString()}` : ""
    return request<CodeThreadLaunch[]>(`/code/threads${qs}`)
  },
  launchCodeThread: (body: {
    repo: string
    title: string
    prompt: string
    tier?: CodeTier
    base_ref?: string
    skills?: string[]
    dry_run?: boolean
  }) =>
    request<CodeThreadLaunchOutcome>("/code/threads", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  listCodeSkills: (repo?: string, tier?: CodeTier) => {
    const params = new URLSearchParams()
    if (repo) params.set("repo", repo)
    if (tier) params.set("tier", tier)
    const qs = params.toString() ? `?${params.toString()}` : ""
    return request<WorkerSkillInfo[]>(`/code/skills${qs}`)
  },
  runCodeCycle: (body?: {
    dry_run?: boolean
    max_per_run?: number
    repo?: string
    tier?: TierPreference
  }) =>
    request<CodeCycleReport>("/code/run", {
      method: "POST",
      body: JSON.stringify(body ?? {}),
    }),
  testCodeConnections: (body?: {
    t3_code?: T3CodeIntegrationConfig
    github?: GitHubIntegrationConfig
  }) =>
    request<CodeTestResult>("/code/test", {
      method: "POST",
      body: JSON.stringify(body ?? {}),
    }),
}
