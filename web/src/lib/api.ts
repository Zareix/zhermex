export interface HealthResponse {
  status: string;
  version: string;
}

export interface UserRecord {
  id: string;
  username: string;
  role: "admin" | "user";
  default_profile_id: string;
  created_at: string;
}

export interface ProfileRecord {
  id: string;
  owner_user_id: string;
  slug: string;
  display_name: string;
  enabled: boolean;
  created_at: string;
}

export interface AuthStatusResponse {
  needs_setup: boolean;
  authenticated: boolean;
  user: UserRecord | null;
  active_profile: ProfileRecord | null;
}

export interface AuthSuccessResponse {
  token: string;
  user: UserRecord;
  active_profile: ProfileRecord;
}

export interface SessionRecord {
  id: string;
  title: string;
  source: string;
  cron_id: string | null;
  model_override: string | null;
  archived: boolean;
  summary: string | null;
  created_at: string;
  updated_at: string;
}

export class ApiClientError extends Error {
  status: number;

  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`/api/v1${path}`, {
    credentials: "include",
    headers: {
      "Content-Type": "application/json",
      ...(init?.headers ?? {}),
    },
    ...init,
  });

  if (res.status === 204) {
    return undefined as T;
  }

  const text = await res.text();
  const data = text ? JSON.parse(text) : null;

  if (!res.ok) {
    throw new ApiClientError(res.status, data?.error ?? `Request failed (${res.status})`);
  }

  return data as T;
}

export const api = {
  health: () => request<HealthResponse>("/health"),
  authStatus: () => request<AuthStatusResponse>("/auth/status"),
  setup: (body: {
    username: string;
    password: string;
    profile_slug?: string;
    profile_name?: string;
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
  listProfiles: () => request<ProfileRecord[]>("/profiles"),
  listSessions: (limit = 15) => request<SessionRecord[]>(`/sessions?limit=${limit}`),
  createSession: (title?: string) =>
    request<SessionRecord>("/sessions", {
      method: "POST",
      body: JSON.stringify({ title }),
    }),
};
