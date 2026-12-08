import { settingsStorage, tokenStorage } from '../storage'
import { normalizeServerUrl } from '../lib/serverUrl'
import type { PickedAttachment } from 'app-attachmentpicker'
import type {
  AttachmentUploadResponse,
  AuthMeResponse,
  AuthStatusResponse,
  AuthSuccessResponse,
  AuthTokenRecord,
  CompactSessionResponse,
  ConfigFullResponse,
  ContentPart,
  CreatedTokenResponse,
  CronDetailResponse,
  CronNotifyPolicy,
  CronPayload,
  CronRecord,
  HealthDetailsResponse,
  HealthResponse,
  McpServerStatus,
  MemoryResponse,
  MemoryTarget,
  ProfileRecord,
  ProviderModelsResponse,
  QueuedMessageRecord,
  QueueDrainResponse,
  SendMessageResponse,
  SteerResponse,
  SessionDetailResponse,
  SessionListItem,
  SessionRecord,
  SessionSearchResult,
  SkillDetail,
  SkillInfo,
  TestNotifyResponse,
  UploadsConfig,
  UsageStatsResponse,
} from './types'

/** Mirrors the server's `UploadsConfig` defaults (docs/CONFIG.md). */
export const DEFAULT_UPLOADS_CONFIG: UploadsConfig = {
  max_file_bytes: 10 * 1024 * 1024,
  max_files_per_message: 10,
  max_message_total_bytes: 25 * 1024 * 1024,
  max_inline_text_bytes: 32 * 1024,
  max_inline_total_bytes: 64 * 1024,
}

/** `sendMessage` / `steerSession` accept plain text or explicit content parts. */
export type MessageContent = string | { content?: string; parts?: ContentPart[] }

export class ApiClientError extends Error {
  status: number

  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}

let unauthorizedHandler: (() => void) | null = null

/** Registers the app-wide callback fired when a token-bearing request is rejected with 401. */
export function setUnauthorizedHandler(handler: (() => void) | null): void {
  unauthorizedHandler = handler
}

export function reportUnauthorized(): void {
  unauthorizedHandler?.()
}

export { isInsecureServerUrl, normalizeServerUrl } from '../lib/serverUrl'

export function formatNetworkError(error: unknown): string {
  if (error instanceof ApiClientError) {
    return error.message
  }
  const raw = error instanceof Error ? error.message : String(error)
  const localized = raw.match(/NSLocalizedDescription=([^,}]+)/)
  if (localized?.[1]) {
    return localized[1].trim()
  }
  const firstLine = raw.split('\n')[0] ?? raw
  return firstLine.length > 120 ? `${firstLine.slice(0, 117)}…` : firstLine
}

interface RequestOptions {
  method?: 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE'
  body?: unknown
  signal?: AbortSignal
  baseUrl?: string
  token?: string | null
  profileSlug?: string | null
}

async function request<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const baseUrl = normalizeServerUrl(options.baseUrl ?? settingsStorage.getServerUrl())
  const token = options.token !== undefined ? options.token : tokenStorage.getToken()
  const profileSlug =
    options.profileSlug !== undefined ? options.profileSlug : settingsStorage.getProfileSlug()

  const headers: Record<string, string> = {
    Accept: 'application/json',
  }
  if (options.body !== undefined) {
    headers['Content-Type'] = 'application/json'
  }
  if (token) {
    headers['Authorization'] = `Bearer ${token}`
  }
  if (profileSlug) {
    headers['X-Zhermex-Profile'] = profileSlug
  }

  const response = await fetch(`${baseUrl}/api/v1${path}`, {
    method: options.method ?? 'GET',
    headers,
    body: options.body !== undefined ? JSON.stringify(options.body) : undefined,
    signal: options.signal,
  })

  if (response.status === 204) {
    return undefined as T
  }

  const text = await response.text()
  let parsed: unknown = null
  if (text.length > 0) {
    try {
      parsed = JSON.parse(text)
    } catch {
      parsed = null
    }
  }

  if (!response.ok) {
    if (response.status === 401 && token) {
      reportUnauthorized()
    }
    const errorMessage =
      parsed !== null &&
      typeof parsed === 'object' &&
      !Array.isArray(parsed) &&
      'error' in parsed &&
      typeof parsed.error === 'string'
        ? parsed.error
        : `Request failed (HTTP ${response.status})`
    throw new ApiClientError(response.status, errorMessage)
  }

  return parsed as T
}

export async function checkHealth(serverUrl: string, signal?: AbortSignal): Promise<HealthResponse> {
  return request<HealthResponse>('/health', {
    baseUrl: serverUrl,
    token: null,
    profileSlug: null,
    signal,
  })
}

export const zhermexApi = {
  health: (serverUrl?: string, signal?: AbortSignal) =>
    request<HealthResponse>('/health', { baseUrl: serverUrl, token: null, profileSlug: null, signal }),

  healthDetails: () => request<HealthDetailsResponse>('/health/details'),

  usageStats: (days = 30) => request<UsageStatsResponse>(`/stats?days=${days}`),

  authStatus: (serverUrl?: string, token?: string | null) =>
    request<AuthStatusResponse>('/auth/status', { baseUrl: serverUrl, token }),

  me: (serverUrl?: string, token?: string | null) =>
    request<AuthMeResponse>('/auth/me', { baseUrl: serverUrl, token }),

  login: (
    body: { username: string; password: string; label?: string },
    serverUrl?: string,
  ) =>
    request<AuthSuccessResponse>('/auth/login', {
      method: 'POST',
      body,
      baseUrl: serverUrl,
      token: null,
      profileSlug: null,
    }),

  logout: () => request<void>('/auth/logout', { method: 'POST' }),

  listProfiles: (serverUrl?: string, token?: string | null) =>
    request<ProfileRecord[]>('/profiles', { baseUrl: serverUrl, token }),

  createProfile: (body: { slug: string; display_name: string }) =>
    request<ProfileRecord>('/profiles', { method: 'POST', body }),

  listTokens: () => request<AuthTokenRecord[]>('/auth/tokens'),

  createToken: (body: { label: string; ttl_days?: number }) =>
    request<CreatedTokenResponse>('/auth/tokens', { method: 'POST', body }),

  revokeToken: (id: string) =>
    request<void>(`/auth/tokens/${encodeURIComponent(id)}`, { method: 'DELETE' }),

  listSessions: (limit = 50, includeCrons = true) =>
    request<SessionListItem[]>(`/sessions?limit=${limit}&include_crons=${includeCrons}`),

  searchSessions: (q: string, limit = 20) =>
    request<SessionSearchResult[]>(
      `/sessions/search?q=${encodeURIComponent(q)}&limit=${limit}`,
    ),

  createSession: (title?: string, modelOverride?: string) =>
    request<SessionRecord>('/sessions', {
      method: 'POST',
      body: { title, model_override: modelOverride },
    }),

  getSession: (id: string) => request<SessionDetailResponse>(`/sessions/${encodeURIComponent(id)}`),

  updateSession: (
    id: string,
    body: { title?: string; archived?: boolean; model_override?: string | null },
  ) =>
    request<SessionRecord>(`/sessions/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body,
    }),

  deleteSession: (id: string) =>
    request<void>(`/sessions/${encodeURIComponent(id)}`, { method: 'DELETE' }),

  compactSession: (id: string) =>
    request<CompactSessionResponse>(`/sessions/${encodeURIComponent(id)}/compact`, {
      method: 'POST',
    }),

  sendMessage: (sessionId: string, content: MessageContent, opts?: { queue?: boolean }) => {
    const payload = typeof content === 'string' ? { content } : content
    return request<SendMessageResponse>(`/sessions/${encodeURIComponent(sessionId)}/messages`, {
      method: 'POST',
      body: { ...payload, queue: opts?.queue },
    })
  },

  steerSession: (sessionId: string, content: MessageContent) => {
    const payload = typeof content === 'string' ? { content } : content
    return request<SteerResponse>(`/sessions/${encodeURIComponent(sessionId)}/steer`, {
      method: 'POST',
      body: payload,
    })
  },

  getSessionQueue: (sessionId: string) =>
    request<QueuedMessageRecord[]>(`/sessions/${encodeURIComponent(sessionId)}/queue`),

  deleteQueuedMessage: (sessionId: string, messageId: string) =>
    request<void>(`/sessions/${encodeURIComponent(sessionId)}/queue/${encodeURIComponent(messageId)}`, {
      method: 'DELETE',
    }),

  reorderQueuedMessage: (sessionId: string, messageId: string, position: number) =>
    request<QueuedMessageRecord[]>(
      `/sessions/${encodeURIComponent(sessionId)}/queue/${encodeURIComponent(messageId)}`,
      {
        method: 'PATCH',
        body: { position },
      },
    ),

  drainSessionQueue: (sessionId: string) =>
    request<QueueDrainResponse>(`/sessions/${encodeURIComponent(sessionId)}/queue`, {
      method: 'POST',
    }),

  cancelRun: (runId: string) =>
    request<{ cancelled: boolean }>(`/runs/${encodeURIComponent(runId)}/cancel`, {
      method: 'POST',
    }),

  getConfig: () => request<ConfigFullResponse>('/config'),

  putConfigYaml: (scope: 'profile' | 'global', yaml: string) =>
    request<ConfigFullResponse>('/config', {
      method: 'PUT',
      body: { scope, yaml },
    }),

  listProviderModels: (provider: string) =>
    request<ProviderModelsResponse>(`/providers/${encodeURIComponent(provider)}/models`),

  testNotify: (body?: { notifier?: string; title?: string; body?: string }) =>
    request<TestNotifyResponse>('/notify/test', {
      method: 'POST',
      body: body ?? {},
    }),

  getMemory: (target: MemoryTarget) => request<MemoryResponse>(`/memory/${target}`),

  putMemory: (target: MemoryTarget, content: string) =>
    request<MemoryResponse>(`/memory/${target}`, {
      method: 'PUT',
      body: { content },
    }),

  listSkills: () => request<SkillInfo[]>('/skills'),

  getSkill: (slug: string) => request<SkillDetail>(`/skills/${encodeURIComponent(slug)}`),

  putSkill: (slug: string, content: string) =>
    request<SkillDetail>(`/skills/${encodeURIComponent(slug)}`, {
      method: 'PUT',
      body: { content },
    }),

  deleteSkill: (slug: string) =>
    request<void>(`/skills/${encodeURIComponent(slug)}`, { method: 'DELETE' }),

  listMcpServers: () => request<McpServerStatus[]>('/mcp'),

  reloadMcpServers: () => request<McpServerStatus[]>('/mcp/reload', { method: 'POST' }),

  listCrons: () => request<CronRecord[]>('/crons'),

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
  }) =>
    request<CronRecord>('/crons', {
      method: 'POST',
      body,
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
    },
  ) =>
    request<CronRecord>(`/crons/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body,
    }),

  deleteCron: (id: string) =>
    request<void>(`/crons/${encodeURIComponent(id)}`, { method: 'DELETE' }),

  runCronNow: (id: string) =>
    request<{ triggered: boolean; cron_id: string }>(`/crons/${encodeURIComponent(id)}/run`, {
      method: 'POST',
    }),

  uploadAttachment: async (picked: PickedAttachment, sessionId?: string) => {
    const baseUrl = normalizeServerUrl(settingsStorage.getServerUrl())
    const token = tokenStorage.getToken()
    const profileSlug = settingsStorage.getProfileSlug()

    const headers: Record<string, string> = { Accept: 'application/json' }
    if (token) {
      headers['Authorization'] = `Bearer ${token}`
    }
    if (profileSlug) {
      headers['X-Zhermex-Profile'] = profileSlug
    }
    // NitroUI has no FormData/Blob: fetch accepts a duck-typed `getParts` body
    // and derives the multipart boundary itself (no manual Content-Type!).
    const body = {
      getParts: () => [
        {
          fieldName: 'file',
          uri: picked.path,
          fileName: picked.filename,
          type: picked.mimeType || 'application/octet-stream',
        },
        ...(sessionId ? [{ fieldName: 'session_id', string: sessionId }] : []),
      ],
    }

    const response = await fetch(`${baseUrl}/api/v1/attachments`, {
      method: 'POST',
      headers,
      body,
    })

    const text = await response.text()
    let parsed: unknown = null
    if (text.length > 0) {
      try {
        parsed = JSON.parse(text)
      } catch {
        parsed = null
      }
    }
    if (!response.ok) {
      if (response.status === 401 && token) {
        reportUnauthorized()
      }
      const errorMessage =
        parsed !== null &&
        typeof parsed === 'object' &&
        !Array.isArray(parsed) &&
        'error' in parsed &&
        typeof parsed.error === 'string'
          ? parsed.error
          : `Upload failed (HTTP ${response.status})`
      throw new ApiClientError(response.status, errorMessage)
    }
    return parsed as AttachmentUploadResponse
  },

  deleteAttachment: (id: string) =>
    request<void>(`/attachments/${encodeURIComponent(id)}`, { method: 'DELETE' }),

  fetchAttachmentBytes: async (id: string): Promise<ArrayBuffer> => {
    const baseUrl = normalizeServerUrl(settingsStorage.getServerUrl())
    const token = tokenStorage.getToken()
    const profileSlug = settingsStorage.getProfileSlug()

    const headers: Record<string, string> = {}
    if (token) {
      headers['Authorization'] = `Bearer ${token}`
    }
    if (profileSlug) {
      headers['X-Zhermex-Profile'] = profileSlug
    }

    const response = await fetch(
      `${baseUrl}/api/v1/attachments/${encodeURIComponent(id)}`,
      { headers },
    )
    if (!response.ok) {
      if (response.status === 401 && token) {
        reportUnauthorized()
      }
      throw new ApiClientError(response.status, `Failed to load attachment (HTTP ${response.status})`)
    }
    return response.arrayBuffer()
  },
}
