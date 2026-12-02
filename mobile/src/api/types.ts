export interface HealthResponse {
  status: string
  version: string
}

export interface UserRecord {
  id: string
  username: string
  role: 'admin' | 'user'
  default_profile_id: string
  created_at: string
}

export interface ProfileRecord {
  id: string
  owner_user_id: string
  slug: string
  display_name: string
  enabled: boolean
  created_at: string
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
  profile_yaml: string
  global_yaml: string
  providers: string[]
  notifiers: string[]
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
}

export interface SessionDetailResponse {
  session: SessionRecord
  messages: MessageRecord[]
  active_run: RunRecord | null
  latest_seq: number
}

export interface SendMessageResponse {
  run_id: string
  message_id: string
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
  | { type: 'run_completed'; usage: TokenUsage | null }
  | { type: 'run_failed'; error: string }
  | { type: 'run_cancelled' }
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
}
