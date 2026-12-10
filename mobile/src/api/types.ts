export interface HealthResponse {
  status: string
  version: string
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
  avg_ttft_ms: number | null
  avg_duration_ms: number | null
  estimated_cost_usd: number | null
}

export interface SourceBucket {
  runs: number
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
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
  estimated_cost_usd: number | null
}

export interface ModelUsageStat {
  model: string
  runs: number
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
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
  log_format: 'compact' | 'json'
  otlp_enabled: boolean
  otlp_protocol: 'http_protobuf' | 'grpc'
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

export interface UserRecord {
  id: string
  username: string
  role: 'admin' | 'user'
  default_profile_id: string
  created_at: string
}

export interface ProfileAvatar {
  bot: string
  color?: string
  shading?: 'fabric' | 'plastic' | 'crisp' | 'smooth' | 'flat'
  hat?: 'none' | 'beret' | 'beanie' | 'party' | 'crown'
  glasses?: 'none' | 'round' | 'square' | 'shades'
  headphones?: boolean
  bow_tie?: boolean
  face?: 'eyes' | 'mouth'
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

export interface AuthStatusResponse {
  needs_setup: boolean
  authenticated: boolean
  user: UserRecord | null
  active_profile: ProfileRecord | null
}

export interface AuthSuccessResponse {
  token: string
  user: UserRecord
  active_profile: ProfileRecord
}

export interface AuthMeResponse {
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

export interface SessionListItem extends SessionRecord {
  is_running: boolean
}

export interface SessionSearchResult {
  session_id: string
  session_title: string
  message_id: string
  snippet: string
}

export interface CompactSessionResponse {
  compacted: boolean
  compacted_messages: number
  summary: string | null
  summary_through_message_id: string | null
}

export interface ModelConfig {
  provider: string
  name: string
  temperature: number | null
  max_tokens: number | null
}

export interface ProfileConfigSummary {
  model: ModelConfig
}

export interface ConfigSummaryResponse {
  profile: ProfileConfigSummary
  providers: string[]
}

export interface ProviderModelInfo {
  id: string
  name: string | null
  owned_by: string | null
  /** Whether the model accepts image inputs; null/undefined when unknown. */
  supports_vision?: boolean | null
}

export interface ProviderModelsResponse {
  provider: string
  supported: boolean
  models: ProviderModelInfo[]
  error: string | null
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

export type MemoryTarget = 'memory' | 'user' | 'soul'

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
}

export interface SkillDetail {
  slug: string
  name: string
  description: string
  content: string
  files: string[]
}

export interface McpToolInfo {
  name: string
  full_name: string
  description: string
}

export interface McpServerStatus {
  name: string
  transport: 'stdio' | 'streamable_http'
  enabled: boolean
  connected: boolean
  tools: McpToolInfo[]
  error: string | null
}

export interface ConfigFullResponse {
  profile: {
    model: ModelConfig
    /** Fallback vision-capable model: attachments stay allowed even when the
     * active model cannot see images (the server downgrades to text context). */
    vision_model?: ModelConfig | null
    notifications: {
      default_notifier: string | null
      on_long_run_secs: number | null
      on_cron_failure: boolean
    }
    tools: {
      web_fetch: { provider: string; command: string }
      web_search: { provider: string; url: string; command: string }
    }
  }
  /** Only the uploads limits matter client-side; other globals are server-only. */
  global?: {
    uploads?: UploadsConfig
  }
  profile_yaml: string
  global_yaml: string
  providers: string[]
  notifiers: string[]
}

export interface UploadsConfig {
  max_file_bytes: number
  max_files_per_message: number
  max_message_total_bytes: number
  max_inline_text_bytes: number
  max_inline_total_bytes: number
}

export interface TestNotifyResponse {
  sent: boolean
  notifier: string
}

export type CronKind = 'prompt' | 'script'
export type CronNotifyPolicy = 'never' | 'on_error' | 'on_output' | 'always'

export type CronPayload =
  | {
      kind: 'prompt'
      prompt: string
      skills: string[]
      preflight: string | null
      model_override: string | null
    }
  | {
      kind: 'script'
      command: string
      cwd: string | null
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

export type MessageRole = 'system' | 'user' | 'assistant' | 'tool'

export type ContentPart =
  | { type: 'text'; text: string }
  | { type: 'thinking'; text: string }
  | { type: 'image_url'; url: string }
  | { type: 'tool_call'; id: string; name: string; arguments: unknown }
  | { type: 'tool_result'; tool_call_id: string; content: string; is_error: boolean }
  | {
      type: 'attachment'
      id: string
      filename: string
      mime_type: string
      size_bytes: number
    }

export interface TokenUsage {
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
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
  model_used: string | null
  usage: TokenUsage | null
  ttft_ms?: number | null
  turns_count?: number
  /** Wall-clock turn duration (server-persisted, or derived for older runs). */
  duration_ms?: number | null
}

export interface SessionDetailResponse {
  session: SessionRecord
  messages: MessageRecord[]
  active_run: RunRecord | null
  /** Every run (turn) of the session, oldest first. Older servers omit it. */
  runs?: RunRecord[]
  latest_seq: number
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

export interface AttachmentUploadResponse {
  id: string
  filename: string
  mime_type: string
  size_bytes: number
  is_image: boolean
  created_at: string
  url: string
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

export type SessionEvent = {
  seq: number
  run_id: string
  session_id: string
  timestamp: string
} & (
  | { type: 'run_started'; model: string }
  | { type: 'thinking_delta'; delta: string }
  | { type: 'text_delta'; delta: string }
  | { type: 'tool_started'; tool_call_id: string; name: string; arguments: unknown }
  | { type: 'tool_output'; tool_call_id: string; chunk: string }
  | { type: 'tool_finished'; tool_call_id: string; content: string; is_error: boolean }
  | { type: 'message_committed'; message_id: string; role: MessageRole }
  | { type: 'context_compacted'; compacted_messages: number; summary_chars: number }
  | {
      type: 'session_updated'
      target_session_id: string
      title?: string
      archived?: boolean
      model_override?: string | null
    }
  | { type: 'session_deleted'; target_session_id: string }
  | { type: 'run_completed'; usage: TokenUsage | null; duration_ms?: number }
  | { type: 'run_failed'; error: string }
  | { type: 'run_cancelled' }
  | { type: 'run_steered'; message_id: string }
  | { type: 'message_queued'; message_id: string; position: number }
  | { type: 'message_dequeued'; message_id: string; position: number }
  | { type: 'queue_drained'; message_id: string; position: number }
)

export interface LiveToolCall {
  id: string
  name: string
  arguments: unknown
  output: string
  status: 'running' | 'done' | 'error'
}

export interface LiveStreamState {
  connected: boolean
  isRunning: boolean
  activeRunId: string | null
  activeModel: string | null
  thinking: string
  text: string
  toolCalls: LiveToolCall[]
  error: string | null
  /** ISO timestamp of the active run's start (drives the live timer). */
  runStartedAt: string | null
  /** Authoritative duration from the last `run_completed` seen on this stream. */
  lastCompletion: { runId: string; durationMs: number } | null
}

/** Connection/run lifecycle snapshot (meta channel). */
export interface StreamMetaSnapshot {
  connected: boolean
  isRunning: boolean
  activeRunId: string | null
  activeModel: string | null
  hasLiveContent: boolean
  error: string | null
  runStartedAt: string | null
  lastCompletion: { runId: string; durationMs: number } | null
}

/** Live-block content snapshot (live channel). */
export interface StreamLiveSnapshot {
  isRunning: boolean
  activeModel: string | null
  runStartedAt: string | null
  hasThinking: boolean
  /** True once thinking phase is done (text/tool started, message committed, or run stopped). */
  thinkingDone: boolean
  /** Character count of thinking; while collapsed and still thinking, stays 0 to avoid re-renders. */
  thinkingChars: number
  /** Full thinking text when expanded (empty string when collapsed so collapsed deltas never churn snapshots). */
  thinking: string
  thinkingExpanded: boolean
  text: string
  /** Tool call metadata list for rendering live tool blocks (output is NOT updated while a tool is collapsed). */
  toolCalls: LiveToolCall[]
}
