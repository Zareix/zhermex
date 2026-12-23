export type SettingsScope = "profile" | "global"

export const SETTINGS_TABS = [
  // Active profile (profiles/<slug>/profile.yaml & state.db)
  "profile",
  "web",
  "mcp",
  "secrets",
  "code",
  "profile-yaml",
  // Global instance (config.yaml & global.db)
  "providers",
  "notifiers",
  "integrations",
  "server",
  "observability",
  "tokens",
  "global-yaml",
] as const

export type SettingsTab = (typeof SETTINGS_TABS)[number]

export interface SettingsTabMeta {
  id: SettingsTab
  scope: SettingsScope
  label: string
  shortLabel: string
  description: string
  sourceFile: "profile.yaml" | "config.yaml" | "account"
}

export const SETTINGS_TAB_META: Record<SettingsTab, SettingsTabMeta> = {
  profile: {
    id: "profile",
    scope: "profile",
    label: "Agent & Model",
    shortLabel: "Agent",
    description:
      "Primary model, vision override, context compaction, notification rules, and profile environment variables.",
    sourceFile: "profile.yaml",
  },
  web: {
    id: "web",
    scope: "profile",
    label: "Web Tools",
    shortLabel: "Web",
    description: "Backend providers for the agent's web_search and web_fetch tools.",
    sourceFile: "profile.yaml",
  },
  mcp: {
    id: "mcp",
    scope: "profile",
    label: "MCP Servers",
    shortLabel: "MCP",
    description: "Local stdio and remote Streamable HTTP MCP servers attached to this profile.",
    sourceFile: "profile.yaml",
  },
  secrets: {
    id: "secrets",
    scope: "profile",
    label: "Secrets",
    shortLabel: "Secrets",
    description: "Encrypted per-profile secret vault backend and write-only secret entries.",
    sourceFile: "profile.yaml",
  },
  code: {
    id: "code",
    scope: "profile",
    label: "Code",
    shortLabel: "Code",
    description: "GitHub issue orchestration, repositories, tier labels, and worker models.",
    sourceFile: "profile.yaml",
  },
  "profile-yaml": {
    id: "profile-yaml",
    scope: "profile",
    label: "profile.yaml",
    shortLabel: "YAML",
    description: "Direct validated YAML editor for this profile's configuration file.",
    sourceFile: "profile.yaml",
  },
  providers: {
    id: "providers",
    scope: "global",
    label: "LLM Providers",
    shortLabel: "Providers",
    description: "OpenAI-compatible LLM endpoints shared across every profile on this instance.",
    sourceFile: "config.yaml",
  },
  notifiers: {
    id: "notifiers",
    scope: "global",
    label: "Notifiers",
    shortLabel: "Notifiers",
    description: "Native iOS APNs, Bark, and webhook notification channels shared across profiles.",
    sourceFile: "config.yaml",
  },
  integrations: {
    id: "integrations",
    scope: "global",
    label: "Integrations",
    shortLabel: "Integrations",
    description: "T3 Code worker and GitHub issue tracker credentials shared across profiles.",
    sourceFile: "config.yaml",
  },
  server: {
    id: "server",
    scope: "global",
    label: "Server & Storage",
    shortLabel: "Server",
    description: "HTTP server, auth cookies, file upload limits, and SQLite retention policies.",
    sourceFile: "config.yaml",
  },
  observability: {
    id: "observability",
    scope: "global",
    label: "Observability",
    shortLabel: "OTLP",
    description: "Opt-in OpenTelemetry (OTLP) GenAI trace export for the Zhermex daemon.",
    sourceFile: "config.yaml",
  },
  tokens: {
    id: "tokens",
    scope: "global",
    label: "API Tokens",
    shortLabel: "Tokens",
    description: "Account-wide Bearer tokens for mobile apps, desktop clients, CLI, and scripts.",
    sourceFile: "account",
  },
  "global-yaml": {
    id: "global-yaml",
    scope: "global",
    label: "config.yaml",
    shortLabel: "YAML",
    description: "Direct validated YAML editor for the global instance configuration file.",
    sourceFile: "config.yaml",
  },
}

export const PROFILE_SETTINGS_TABS: readonly SettingsTab[] = SETTINGS_TABS.filter(
  (tab) => SETTINGS_TAB_META[tab].scope === "profile",
)

export const GLOBAL_SETTINGS_TABS: readonly SettingsTab[] = SETTINGS_TABS.filter(
  (tab) => SETTINGS_TAB_META[tab].scope === "global",
)

const LEGACY_TAB_ALIASES: Record<string, SettingsTab> = {
  global: "providers",
  yaml: "profile-yaml",
}

export function isSettingsTab(value: string): value is SettingsTab {
  return (SETTINGS_TABS as readonly string[]).includes(value)
}

export function resolveSettingsTab(value: string): SettingsTab | null {
  if (isSettingsTab(value)) return value
  return LEGACY_TAB_ALIASES[value] ?? null
}
