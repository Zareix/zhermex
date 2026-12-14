import {
  BellIcon,
  DeviceMobileIcon,
  FloppyDiskIcon,
  PaperPlaneTiltIcon,
  PlusIcon,
  TrashIcon,
} from "@phosphor-icons/react"
import { useForm } from "@tanstack/react-form"

import { type EnvRow } from "@/components/settings/ProfileSettingsForm"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import {
  Field,
  FieldContent,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
import { FieldHint } from "@/components/ui/field-hint"
import { Input } from "@/components/ui/input"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Separator } from "@/components/ui/separator"
import { Switch } from "@/components/ui/switch"
import { Textarea } from "@/components/ui/textarea"
import {
  type ConfigResponse,
  type GlobalConfig,
  type LogFormat,
  type NotifierConfig,
  type NotifierKind,
  type NotifierLinkMode,
  type OtlpProtocol,
  type ProviderConfig,
  type StorageConfig,
  type UploadsConfig,
  DEFAULT_STORAGE_CONFIG,
  DEFAULT_UPLOADS_CONFIG,
} from "@/lib/api"

interface ProviderRow {
  name: string
  base_url: string
  api_key: string
  default_headers: Record<string, string>
}

type ApnsSandboxMode = "auto" | "sandbox" | "production"

interface NotifierRow {
  name: string
  kind: NotifierKind
  method: string
  url: string
  body_template: string
  headers: Record<string, string>
  link_mode: NotifierLinkMode
  apns_team_id: string
  apns_key_id: string
  apns_bundle_id: string
  apns_private_key: string
  apns_sandbox: ApnsSandboxMode
}

const APNS_SANDBOX_MODE_ITEMS: Record<ApnsSandboxMode, string> = {
  auto: "Auto (per device)",
  sandbox: "Sandbox (Xcode / Debug)",
  production: "Production (TestFlight / Release)",
}

const LOG_FORMAT_ITEMS: Record<LogFormat, string> = {
  compact: "Compact (text)",
  json: "JSON (structured)",
}

const NOTIFIER_LINK_MODE_ITEMS: Record<NotifierLinkMode, string> = {
  web: "Web URL",
  app: "Native app (zhermex://)",
  none: "None",
}

const OTLP_PROTOCOL_ITEMS: Record<OtlpProtocol, string> = {
  http_protobuf: "HTTP / Protobuf",
  grpc: "gRPC",
}

const BARK_TEMPLATE = `{
  "title": {{title | json}},
  "body": {{body | json}},
  "group": {{group | json}},
  "sound": "minuet"{% if url %},
  "url": {{url | json}}{% endif %}
}`

interface GlobalFormValues {
  bind: string
  publicUrl: string
  cookieSecure: boolean
  sessionTtlDays: number
  logFormat: LogFormat
  uploadMaxFileMb: number
  uploadMaxFiles: number
  uploadMaxTotalMb: number
  uploadInlineTextKib: number
  uploadInlineTotalKib: number
  providers: ProviderRow[]
  notifiers: NotifierRow[]
  otlpEnabled: boolean
  otlpEndpoint: string
  otlpProtocol: OtlpProtocol
  otlpServiceName: string
  otlpCaptureContent: boolean
  otlpHeaders: EnvRow[]
  storageAutoVacuumMigrate: boolean
  retentionEnabled: boolean
  retentionArchivedDays: string
  retentionInactiveDays: string
  retentionRunEventsDays: string
  retentionVacuum: boolean
}

function uploadsToFormValues(
  u: UploadsConfig,
): Pick<
  GlobalFormValues,
  | "uploadMaxFileMb"
  | "uploadMaxFiles"
  | "uploadMaxTotalMb"
  | "uploadInlineTextKib"
  | "uploadInlineTotalKib"
> {
  return {
    uploadMaxFileMb: Math.round((u.max_file_bytes / (1024 * 1024)) * 10) / 10,
    uploadMaxFiles: u.max_files_per_message,
    uploadMaxTotalMb: Math.round((u.max_message_total_bytes / (1024 * 1024)) * 10) / 10,
    uploadInlineTextKib: Math.round(u.max_inline_text_bytes / 1024),
    uploadInlineTotalKib: Math.round(u.max_inline_total_bytes / 1024),
  }
}

function formValuesToUploads(v: GlobalFormValues): UploadsConfig {
  return {
    max_file_bytes: Math.max(1, Math.round(v.uploadMaxFileMb * 1024 * 1024)),
    max_files_per_message: Math.max(1, Math.round(v.uploadMaxFiles)),
    max_message_total_bytes: Math.max(1, Math.round(v.uploadMaxTotalMb * 1024 * 1024)),
    max_inline_text_bytes: Math.max(1, Math.round(v.uploadInlineTextKib * 1024)),
    max_inline_total_bytes: Math.max(1, Math.round(v.uploadInlineTotalKib * 1024)),
  }
}

function parseOptionalDays(raw: string): number | null {
  const trimmed = raw.trim()
  if (!trimmed) return null
  const n = Number(trimmed)
  if (!Number.isFinite(n) || n < 0) return null
  return Math.floor(n)
}

function formValuesToStorage(v: GlobalFormValues): StorageConfig {
  return {
    auto_vacuum_migrate: v.storageAutoVacuumMigrate,
    retention: {
      enabled: v.retentionEnabled,
      archived_sessions_days: parseOptionalDays(v.retentionArchivedDays),
      inactive_sessions_days: parseOptionalDays(v.retentionInactiveDays),
      run_events_days: parseOptionalDays(v.retentionRunEventsDays),
      vacuum: v.retentionVacuum,
    },
  }
}

function globalToFormValues(g: GlobalConfig): GlobalFormValues {
  const { otlp } = g.observability
  const storage = g.storage ?? DEFAULT_STORAGE_CONFIG
  const { retention } = storage
  return {
    bind: g.server.bind,
    publicUrl: g.server.public_url ?? "",
    cookieSecure: g.server.cookie_secure,
    sessionTtlDays: g.server.session_ttl_days,
    logFormat: g.server.log_format,
    ...uploadsToFormValues(g.uploads ?? DEFAULT_UPLOADS_CONFIG),
    providers: Object.entries(g.providers).map(([name, cfg]) => ({
      name,
      base_url: cfg.base_url,
      api_key: cfg.api_key,
      default_headers: cfg.default_headers,
    })),
    notifiers: Object.entries(g.notifiers).map(([name, cfg]) => ({
      name,
      kind: cfg.kind,
      method: cfg.method || "POST",
      url: cfg.url,
      body_template: cfg.body_template ?? "",
      headers: cfg.headers,
      link_mode: cfg.link_mode ?? (cfg.kind === "apns" ? "app" : "web"),
      apns_team_id: cfg.apns?.team_id ?? "",
      apns_key_id: cfg.apns?.key_id ?? "",
      apns_bundle_id: cfg.apns?.bundle_id ?? "",
      apns_private_key: cfg.apns?.private_key ?? "",
      apns_sandbox:
        cfg.apns?.sandbox === true
          ? "sandbox"
          : cfg.apns?.sandbox === false
            ? "production"
            : "auto",
    })),
    otlpEnabled: otlp.enabled,
    otlpEndpoint: otlp.endpoint,
    otlpProtocol: otlp.protocol,
    otlpServiceName: otlp.service_name,
    otlpCaptureContent: otlp.capture_content,
    otlpHeaders: Object.entries(otlp.headers).map(([key, value]) => ({ key, value })),
    storageAutoVacuumMigrate: storage.auto_vacuum_migrate,
    retentionEnabled: retention.enabled,
    retentionArchivedDays:
      retention.archived_sessions_days != null ? String(retention.archived_sessions_days) : "",
    retentionInactiveDays:
      retention.inactive_sessions_days != null ? String(retention.inactive_sessions_days) : "",
    retentionRunEventsDays:
      retention.run_events_days != null ? String(retention.run_events_days) : "",
    retentionVacuum: retention.vacuum,
  }
}

function formValuesToGlobal(v: GlobalFormValues, base: GlobalConfig): GlobalConfig {
  const providers: Record<string, ProviderConfig> = {}
  for (const p of v.providers) {
    const key = p.name.trim()
    if (!key) continue
    providers[key] = {
      kind: "openai_compat",
      base_url: p.base_url.trim(),
      api_key: p.api_key,
      default_headers: p.default_headers,
    }
  }

  const notifiers: Record<string, NotifierConfig> = {}
  for (const n of v.notifiers) {
    const key = n.name.trim()
    if (!key) continue
    if (n.kind === "apns") {
      notifiers[key] = {
        kind: "apns",
        method: "POST",
        url: "",
        headers: {},
        body_template: null,
        link_mode: n.link_mode === "none" ? "none" : "app",
        apns: {
          team_id: n.apns_team_id.trim(),
          key_id: n.apns_key_id.trim(),
          bundle_id: n.apns_bundle_id.trim(),
          private_key: n.apns_private_key,
          sandbox:
            n.apns_sandbox === "sandbox" ? true : n.apns_sandbox === "production" ? false : null,
        },
      }
    } else {
      notifiers[key] = {
        kind: "webhook",
        method: n.method || "POST",
        url: n.url.trim(),
        headers: n.headers,
        body_template: n.body_template.trim() === "" ? null : n.body_template,
        link_mode: n.link_mode,
      }
    }
  }

  const otlpHeaders: Record<string, string> = {}
  for (const row of v.otlpHeaders) {
    const key = row.key.trim()
    if (key) otlpHeaders[key] = row.value
  }

  const trimmedPublicUrl = v.publicUrl.trim()

  return {
    server: {
      bind: v.bind.trim() || "127.0.0.1:8787",
      public_url: trimmedPublicUrl === "" ? null : trimmedPublicUrl,
      cookie_secure: v.cookieSecure,
      session_ttl_days: Number(v.sessionTtlDays) || 30,
      log_format: v.logFormat,
    },
    providers,
    notifiers,
    uploads: formValuesToUploads(v),
    storage: formValuesToStorage(v),
    observability: {
      otlp: {
        enabled: v.otlpEnabled,
        endpoint: v.otlpEndpoint.trim(),
        protocol: v.otlpProtocol,
        service_name: v.otlpServiceName.trim() || "zhermex",
        headers: otlpHeaders,
        capture_content: v.otlpCaptureContent,
      },
      model_pricing: base.observability.model_pricing,
    },
  }
}

export function GlobalSettingsForm({
  data,
  onSave,
  onTestNotify,
  isSaving,
  isTestingNotify,
}: {
  data: ConfigResponse
  onSave: (global: GlobalConfig) => Promise<void>
  onTestNotify: (notifier: string) => void
  isSaving: boolean
  isTestingNotify: boolean
}) {
  const form = useForm({
    defaultValues: globalToFormValues(data.global),
    onSubmit: async ({ value }) => {
      await onSave(formValuesToGlobal(value, data.global))
    },
  })

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault()
        e.stopPropagation()
        void form.handleSubmit()
      }}
      className="space-y-4"
    >
      {/* Providers */}
      <Card>
        <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-2">
          <div>
            <CardTitle className="text-base">LLM Providers</CardTitle>
            <CardDescription>
              OpenAI-compatible endpoints shared across profiles. Reference API keys via{" "}
              <code>{"${ENV_VAR}"}</code>.
            </CardDescription>
          </div>
          <form.Field name="providers" mode="array">
            {(field) => (
              <Button
                type="button"
                variant="outline"
                size="xs"
                onClick={() =>
                  field.pushValue({
                    name: "",
                    base_url: "https://api.openai.com/v1",
                    api_key: "${OPENAI_API_KEY}",
                    default_headers: {},
                  })
                }
              >
                <PlusIcon className="size-3.5" />
                <span>Add provider</span>
              </Button>
            )}
          </form.Field>
        </CardHeader>
        <CardContent>
          <form.Field name="providers" mode="array">
            {(field) => (
              <div className="space-y-4">
                {field.state.value.map((prov, idx) => (
                  <div
                    key={idx}
                    className="space-y-3 rounded-lg border border-border bg-muted/20 p-3.5"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <Badge variant="outline" className="font-mono text-[10px]">
                        openai_compat
                      </Badge>
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-xs"
                        aria-label="Remove provider"
                        onClick={() => field.removeValue(idx)}
                      >
                        <TrashIcon className="size-3.5 text-muted-foreground hover:text-destructive" />
                      </Button>
                    </div>
                    <div className="grid gap-3 sm:grid-cols-3">
                      <form.Field name={`providers[${idx}].name`}>
                        {(sub) => (
                          <Field>
                            <FieldLabel>Name</FieldLabel>
                            <Input
                              value={sub.state.value}
                              onChange={(e) => sub.handleChange(e.target.value)}
                              placeholder="opencode_go"
                              className="font-mono"
                            />
                          </Field>
                        )}
                      </form.Field>
                      <form.Field name={`providers[${idx}].base_url`}>
                        {(sub) => (
                          <Field className="sm:col-span-2">
                            <FieldLabel>Base URL</FieldLabel>
                            <Input
                              value={sub.state.value}
                              onChange={(e) => sub.handleChange(e.target.value)}
                              placeholder="https://opencode.ai/zen/go/v1"
                              className="font-mono"
                            />
                          </Field>
                        )}
                      </form.Field>
                    </div>
                    <form.Field name={`providers[${idx}].api_key`}>
                      {(sub) => (
                        <Field>
                          <FieldLabel>API Key / Env reference</FieldLabel>
                          <Input
                            value={sub.state.value}
                            onChange={(e) => sub.handleChange(e.target.value)}
                            placeholder="${OPENCODE_GO_API_KEY}"
                            className="font-mono"
                          />
                        </Field>
                      )}
                    </form.Field>
                    {prov.name === "" && (
                      <p className="text-[11px] text-muted-foreground">
                        Give this provider a short slug name (e.g. <code>openrouter</code>).
                      </p>
                    )}
                  </div>
                ))}
              </div>
            )}
          </form.Field>
        </CardContent>
      </Card>

      {/* Notifiers / APNs & Webhooks */}
      <Card>
        <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-2">
          <div>
            <CardTitle className="text-base">Notifiers (iOS APNs, Bark & Webhooks)</CardTitle>
            <CardDescription>
              Configure native iOS APNs or push webhooks for long-running tasks, crons, and the{" "}
              <code>notify</code> tool.
            </CardDescription>
          </div>
          <form.Field name="notifiers" mode="array">
            {(field) => (
              <div className="flex flex-wrap gap-1.5">
                <Button
                  type="button"
                  variant="outline"
                  size="xs"
                  onClick={() =>
                    field.pushValue({
                      name: "ios",
                      kind: "apns",
                      method: "POST",
                      url: "",
                      headers: {},
                      body_template: "",
                      link_mode: "app",
                      apns_team_id: "${APNS_TEAM_ID}",
                      apns_key_id: "${APNS_KEY_ID}",
                      apns_bundle_id: "com.raphaelgc.zhermex",
                      apns_private_key: "${APNS_PRIVATE_KEY}",
                      apns_sandbox: "auto",
                    })
                  }
                >
                  <DeviceMobileIcon className="size-3.5" />
                  <span>Add iOS APNs</span>
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  size="xs"
                  onClick={() =>
                    field.pushValue({
                      name: "bark",
                      kind: "webhook",
                      method: "POST",
                      url: "${BARK_WEBHOOK_URL}",
                      headers: { "Content-Type": "application/json" },
                      body_template: BARK_TEMPLATE,
                      link_mode: "app",
                      apns_team_id: "",
                      apns_key_id: "",
                      apns_bundle_id: "",
                      apns_private_key: "",
                      apns_sandbox: "auto",
                    })
                  }
                >
                  <BellIcon className="size-3.5" />
                  <span>Add Bark preset</span>
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  size="xs"
                  onClick={() =>
                    field.pushValue({
                      name: "",
                      kind: "webhook",
                      method: "POST",
                      url: "",
                      headers: { "Content-Type": "application/json" },
                      body_template: "",
                      link_mode: "web",
                      apns_team_id: "",
                      apns_key_id: "",
                      apns_bundle_id: "",
                      apns_private_key: "",
                      apns_sandbox: "auto",
                    })
                  }
                >
                  <PlusIcon className="size-3.5" />
                  <span>Add webhook</span>
                </Button>
              </div>
            )}
          </form.Field>
        </CardHeader>
        <CardContent>
          <form.Field name="notifiers" mode="array">
            {(field) =>
              field.state.value.length === 0 ? (
                <p className="text-xs text-muted-foreground">
                  No notifiers yet. Click <strong>Add iOS APNs</strong> for native Apple push
                  notifications or <strong>Add Bark preset</strong> for Bark.
                </p>
              ) : (
                <div className="space-y-4">
                  {field.state.value.map((notif, idx) => (
                    <div
                      key={idx}
                      className="space-y-3 rounded-lg border border-border bg-muted/20 p-3.5"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <Badge variant="outline" className="font-mono text-[10px]">
                          {notif.kind}
                        </Badge>
                        <div className="flex items-center gap-1">
                          {notif.name && data.notifiers.includes(notif.name) && (
                            <Button
                              type="button"
                              variant="secondary"
                              size="xs"
                              disabled={isTestingNotify}
                              onClick={() => onTestNotify(notif.name)}
                            >
                              <PaperPlaneTiltIcon className="size-3.5" />
                              <span>Test</span>
                            </Button>
                          )}
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-xs"
                            aria-label="Remove notifier"
                            onClick={() => field.removeValue(idx)}
                          >
                            <TrashIcon className="size-3.5 text-muted-foreground hover:text-destructive" />
                          </Button>
                        </div>
                      </div>

                      {notif.kind === "apns" ? (
                        <div className="space-y-3">
                          <div className="grid gap-3 sm:grid-cols-3">
                            <form.Field name={`notifiers[${idx}].name`}>
                              {(sub) => (
                                <Field>
                                  <FieldLabel>Name</FieldLabel>
                                  <Input
                                    value={sub.state.value}
                                    onChange={(e) => sub.handleChange(e.target.value)}
                                    placeholder="ios"
                                    className="font-mono"
                                  />
                                </Field>
                              )}
                            </form.Field>
                            <form.Field name={`notifiers[${idx}].apns_team_id`}>
                              {(sub) => (
                                <Field>
                                  <FieldLabel>Team ID</FieldLabel>
                                  <Input
                                    value={sub.state.value}
                                    onChange={(e) => sub.handleChange(e.target.value)}
                                    placeholder="KC74NH6SS8"
                                    className="font-mono"
                                  />
                                </Field>
                              )}
                            </form.Field>
                            <form.Field name={`notifiers[${idx}].apns_key_id`}>
                              {(sub) => (
                                <Field>
                                  <FieldLabel>Key ID</FieldLabel>
                                  <Input
                                    value={sub.state.value}
                                    onChange={(e) => sub.handleChange(e.target.value)}
                                    placeholder="${APNS_KEY_ID}"
                                    className="font-mono"
                                  />
                                </Field>
                              )}
                            </form.Field>
                          </div>

                          <div className="grid gap-3 sm:grid-cols-2">
                            <form.Field name={`notifiers[${idx}].apns_bundle_id`}>
                              {(sub) => (
                                <Field>
                                  <FieldLabel>Bundle ID</FieldLabel>
                                  <Input
                                    value={sub.state.value}
                                    onChange={(e) => sub.handleChange(e.target.value)}
                                    placeholder="com.raphaelgc.zhermex"
                                    className="font-mono"
                                  />
                                </Field>
                              )}
                            </form.Field>
                            <form.Field name={`notifiers[${idx}].apns_sandbox`}>
                              {(sub) => (
                                <Field>
                                  <FieldLabel>APNs environment</FieldLabel>
                                  <Select
                                    value={sub.state.value}
                                    items={APNS_SANDBOX_MODE_ITEMS}
                                    onValueChange={(val) => {
                                      if (
                                        val === "auto" ||
                                        val === "sandbox" ||
                                        val === "production"
                                      ) {
                                        sub.handleChange(val)
                                      }
                                    }}
                                  >
                                    <SelectTrigger className="w-full">
                                      <SelectValue />
                                    </SelectTrigger>
                                    <SelectContent>
                                      <SelectItem value="auto">Auto (per device)</SelectItem>
                                      <SelectItem value="sandbox">
                                        Sandbox (Xcode / Debug)
                                      </SelectItem>
                                      <SelectItem value="production">
                                        Production (TestFlight / Release)
                                      </SelectItem>
                                    </SelectContent>
                                  </Select>
                                </Field>
                              )}
                            </form.Field>
                          </div>

                          <form.Field name={`notifiers[${idx}].apns_private_key`}>
                            {(sub) => (
                              <Field>
                                <FieldLabel>Private key (.p8 PEM or file path)</FieldLabel>
                                <Input
                                  value={sub.state.value}
                                  onChange={(e) => sub.handleChange(e.target.value)}
                                  placeholder="${APNS_PRIVATE_KEY}"
                                  className="font-mono"
                                />
                                <FieldDescription>
                                  Use an env var reference like <code>{"${APNS_PRIVATE_KEY}"}</code>{" "}
                                  (PEM or path to <code>AuthKey_*.p8</code>). Literal values are
                                  redacted on read.
                                </FieldDescription>
                              </Field>
                            )}
                          </form.Field>
                        </div>
                      ) : (
                        <>
                          <div className="grid gap-3 sm:grid-cols-4">
                            <form.Field name={`notifiers[${idx}].name`}>
                              {(sub) => (
                                <Field>
                                  <FieldLabel>Name</FieldLabel>
                                  <Input
                                    value={sub.state.value}
                                    onChange={(e) => sub.handleChange(e.target.value)}
                                    placeholder="bark"
                                    className="font-mono"
                                  />
                                </Field>
                              )}
                            </form.Field>
                            <form.Field name={`notifiers[${idx}].method`}>
                              {(sub) => (
                                <Field>
                                  <FieldLabel>Method</FieldLabel>
                                  <Select
                                    value={sub.state.value}
                                    onValueChange={(val) => val && sub.handleChange(val)}
                                  >
                                    <SelectTrigger className="w-full">
                                      <SelectValue />
                                    </SelectTrigger>
                                    <SelectContent>
                                      <SelectItem value="POST">POST</SelectItem>
                                      <SelectItem value="PUT">PUT</SelectItem>
                                      <SelectItem value="GET">GET</SelectItem>
                                    </SelectContent>
                                  </Select>
                                </Field>
                              )}
                            </form.Field>
                            <form.Field name={`notifiers[${idx}].url`}>
                              {(sub) => (
                                <Field className="sm:col-span-2">
                                  <FieldLabel>URL</FieldLabel>
                                  <Input
                                    value={sub.state.value}
                                    onChange={(e) => sub.handleChange(e.target.value)}
                                    placeholder="${BARK_WEBHOOK_URL}"
                                    className="font-mono"
                                  />
                                </Field>
                              )}
                            </form.Field>
                          </div>

                          <form.Field name={`notifiers[${idx}].link_mode`}>
                            {(sub) => (
                              <Field>
                                <FieldLabel className="inline-flex items-center gap-1.5">
                                  <span>Notification links</span>
                                  <FieldHint>
                                    Target opened when tapping a long-run or cron notification.{" "}
                                    <code>Web URL</code> uses <code>server.public_url</code>;{" "}
                                    <code>Native app</code> opens <code>zhermex://</code> (iOS &amp;
                                    Desktop).
                                  </FieldHint>
                                </FieldLabel>
                                <Select
                                  value={sub.state.value}
                                  items={NOTIFIER_LINK_MODE_ITEMS}
                                  onValueChange={(val) => {
                                    if (val === "web" || val === "app" || val === "none") {
                                      sub.handleChange(val)
                                    }
                                  }}
                                >
                                  <SelectTrigger className="w-full sm:max-w-xs">
                                    <SelectValue />
                                  </SelectTrigger>
                                  <SelectContent>
                                    <SelectItem value="web">Web URL</SelectItem>
                                    <SelectItem value="app">Native app (zhermex://)</SelectItem>
                                    <SelectItem value="none">None</SelectItem>
                                  </SelectContent>
                                </Select>
                              </Field>
                            )}
                          </form.Field>

                          <form.Field name={`notifiers[${idx}].body_template`}>
                            {(sub) => (
                              <Field>
                                <FieldLabel>JSON body template (optional)</FieldLabel>
                                <Textarea
                                  value={sub.state.value}
                                  onChange={(e) => sub.handleChange(e.target.value)}
                                  rows={4}
                                  placeholder={BARK_TEMPLATE}
                                  className="min-h-20 font-mono text-base md:text-xs"
                                />
                                <FieldDescription>
                                  Supports <code>{"{{title | json}}"}</code>,{" "}
                                  <code>{"{{body | json}}"}</code>,{" "}
                                  <code>{"{{group | json}}"}</code>, <code>{"{{url | json}}"}</code>
                                  , and conditional blocks like{" "}
                                  <code>{'{% if url %}, "url": {{url | json}}{% endif %}'}</code>.
                                </FieldDescription>
                              </Field>
                            )}
                          </form.Field>
                        </>
                      )}
                    </div>
                  ))}
                </div>
              )
            }
          </form.Field>
        </CardContent>
      </Card>

      {/* Server */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Server & Auth</CardTitle>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <div className="grid gap-4 sm:grid-cols-3">
              <form.Field name="bind">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="srv-bind">Bind address</FieldLabel>
                    <Input
                      id="srv-bind"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      className="font-mono"
                    />
                  </Field>
                )}
              </form.Field>
              <form.Field name="sessionTtlDays">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="srv-ttl">Session TTL (days)</FieldLabel>
                    <Input
                      id="srv-ttl"
                      type="number"
                      min="1"
                      max="365"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(Number(e.target.value))}
                    />
                  </Field>
                )}
              </form.Field>
              <form.Field name="logFormat">
                {(field) => (
                  <Field>
                    <FieldLabel
                      htmlFor="srv-log-format"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Log format</span>
                      <FieldHint>
                        Takes effect on server restart. Can also be overridden via{" "}
                        <code>--log-format</code> or <code>ZHERMEX_LOG_FORMAT</code>.
                      </FieldHint>
                    </FieldLabel>
                    <Select
                      value={field.state.value}
                      items={LOG_FORMAT_ITEMS}
                      onValueChange={(val) => {
                        if (val === "compact" || val === "json") {
                          field.handleChange(val)
                        }
                      }}
                    >
                      <SelectTrigger id="srv-log-format" className="w-full">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="compact">Compact (text)</SelectItem>
                        <SelectItem value="json">JSON (structured)</SelectItem>
                      </SelectContent>
                    </Select>
                  </Field>
                )}
              </form.Field>
            </div>
            <form.Field name="publicUrl">
              {(field) => (
                <Field>
                  <FieldLabel htmlFor="srv-public-url" className="inline-flex items-center gap-1.5">
                    <span>Public URL</span>
                    <FieldHint>
                      External base URL (e.g. <code>https://zhermex.example.com</code>) used for web
                      notification links. Supports <code>{"${ENV_VAR}"}</code> or{" "}
                      <code>ZHERMEX_PUBLIC_URL</code>.
                    </FieldHint>
                  </FieldLabel>
                  <Input
                    id="srv-public-url"
                    value={field.state.value}
                    onChange={(e) => field.handleChange(e.target.value)}
                    placeholder="https://zhermex.example.com"
                    className="font-mono"
                  />
                </Field>
              )}
            </form.Field>
            <form.Field name="cookieSecure">
              {(field) => (
                <Field orientation="horizontal" className="justify-between">
                  <FieldContent>
                    <FieldLabel
                      htmlFor="cookie-secure"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Secure session cookies</span>
                      <FieldHint>Enable when Zhermex is served behind HTTPS.</FieldHint>
                    </FieldLabel>
                  </FieldContent>
                  <Switch
                    id="cookie-secure"
                    checked={field.state.value}
                    onCheckedChange={(checked) => field.handleChange(checked)}
                  />
                </Field>
              )}
            </form.Field>
          </FieldGroup>
        </CardContent>
      </Card>

      {/* Uploads & Attachments */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Uploads &amp; Attachments</CardTitle>
          <CardDescription>
            Limits for chat file uploads (images, documents) enforced in the UI and by the server.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <div className="grid gap-4 sm:grid-cols-2">
              <form.Field name="uploadMaxFileMb">
                {(field) => (
                  <Field>
                    <FieldLabel
                      htmlFor="uploads-max-file"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Max file size (MiB)</span>
                      <FieldHint>Per-file upload limit (default 10 MiB).</FieldHint>
                    </FieldLabel>
                    <Input
                      id="uploads-max-file"
                      type="number"
                      min="0.1"
                      step="0.1"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(Number(e.target.value))}
                    />
                  </Field>
                )}
              </form.Field>
              <form.Field name="uploadMaxFiles">
                {(field) => (
                  <Field>
                    <FieldLabel
                      htmlFor="uploads-max-files"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Max attachments per message</span>
                      <FieldHint>Number of files per message (default 10).</FieldHint>
                    </FieldLabel>
                    <Input
                      id="uploads-max-files"
                      type="number"
                      min="1"
                      step="1"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(Number(e.target.value))}
                    />
                  </Field>
                )}
              </form.Field>
              <form.Field name="uploadMaxTotalMb">
                {(field) => (
                  <Field>
                    <FieldLabel
                      htmlFor="uploads-max-total"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Max total per message (MiB)</span>
                      <FieldHint>Combined size of all attachments (default 25 MiB).</FieldHint>
                    </FieldLabel>
                    <Input
                      id="uploads-max-total"
                      type="number"
                      min="0.1"
                      step="0.1"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(Number(e.target.value))}
                    />
                  </Field>
                )}
              </form.Field>
              <form.Field name="uploadInlineTextKib">
                {(field) => (
                  <Field>
                    <FieldLabel
                      htmlFor="uploads-inline-text"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Inline text file limit (KiB)</span>
                      <FieldHint>
                        Text files up to this size are inlined into the prompt (default 32 KiB).
                      </FieldHint>
                    </FieldLabel>
                    <Input
                      id="uploads-inline-text"
                      type="number"
                      min="1"
                      step="1"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(Number(e.target.value))}
                    />
                  </Field>
                )}
              </form.Field>
              <form.Field name="uploadInlineTotalKib">
                {(field) => (
                  <Field>
                    <FieldLabel
                      htmlFor="uploads-inline-total"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Max total inline text per message (KiB)</span>
                      <FieldHint>Combined inline text budget (default 64 KiB).</FieldHint>
                    </FieldLabel>
                    <Input
                      id="uploads-inline-total"
                      type="number"
                      min="1"
                      step="1"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(Number(e.target.value))}
                    />
                  </Field>
                )}
              </form.Field>
            </div>
          </FieldGroup>
        </CardContent>
      </Card>

      {/* OpenTelemetry (OTLP) */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">OpenTelemetry (OTLP GenAI Traces)</CardTitle>
          <CardDescription>
            Opt-in OTLP exporter compatible with Langfuse, Arize Phoenix, Grafana Tempo, and Jaeger.
            Changes to OTLP exporter settings take effect on server restart.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <form.Field name="otlpEnabled">
              {(field) => (
                <Field orientation="horizontal" className="justify-between">
                  <FieldContent>
                    <FieldLabel htmlFor="otlp-enabled" className="inline-flex items-center gap-1.5">
                      <span>Enable OTLP trace export</span>
                      <FieldHint>Zero overhead when disabled.</FieldHint>
                    </FieldLabel>
                  </FieldContent>
                  <Switch
                    id="otlp-enabled"
                    checked={field.state.value}
                    onCheckedChange={(checked) => field.handleChange(checked)}
                  />
                </Field>
              )}
            </form.Field>

            <div className="grid gap-4 sm:grid-cols-3">
              <form.Field name="otlpEndpoint">
                {(field) => (
                  <Field className="sm:col-span-2">
                    <FieldLabel htmlFor="otlp-endpoint">Endpoint</FieldLabel>
                    <Input
                      id="otlp-endpoint"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="${OTEL_EXPORTER_OTLP_ENDPOINT}"
                      className="font-mono"
                    />
                  </Field>
                )}
              </form.Field>
              <form.Field name="otlpProtocol">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="otlp-protocol">Protocol</FieldLabel>
                    <Select
                      value={field.state.value}
                      items={OTLP_PROTOCOL_ITEMS}
                      onValueChange={(val) => {
                        if (val === "http_protobuf" || val === "grpc") {
                          field.handleChange(val)
                        }
                      }}
                    >
                      <SelectTrigger id="otlp-protocol" className="w-full">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="http_protobuf">HTTP / Protobuf</SelectItem>
                        <SelectItem value="grpc">gRPC</SelectItem>
                      </SelectContent>
                    </Select>
                  </Field>
                )}
              </form.Field>
            </div>

            <div className="grid gap-4 sm:grid-cols-2">
              <form.Field name="otlpServiceName">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="otlp-service-name">Service name</FieldLabel>
                    <Input
                      id="otlp-service-name"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="zhermex"
                      className="font-mono"
                    />
                  </Field>
                )}
              </form.Field>
              <form.Field name="otlpCaptureContent">
                {(field) => (
                  <Field orientation="horizontal" className="items-center justify-between pt-4">
                    <FieldContent>
                      <FieldLabel
                        htmlFor="otlp-capture-content"
                        className="inline-flex items-center gap-1.5"
                      >
                        <span>Capture prompt & tool content</span>
                        <FieldHint>
                          Privacy-first default is off (exports metadata, timings, and tokens only).
                        </FieldHint>
                      </FieldLabel>
                    </FieldContent>
                    <Switch
                      id="otlp-capture-content"
                      checked={field.state.value}
                      onCheckedChange={(checked) => field.handleChange(checked)}
                    />
                  </Field>
                )}
              </form.Field>
            </div>

            <Separator />

            <form.Field name="otlpHeaders" mode="array">
              {(field) => (
                <div className="space-y-2.5">
                  <div className="flex items-center justify-between">
                    <div className="inline-flex items-center gap-1.5">
                      <p className="text-sm font-medium">OTLP headers</p>
                      <FieldHint>
                        Supports <code>{"${ENV_VAR}"}</code> placeholders (e.g.{" "}
                        <code>Authorization</code>).
                      </FieldHint>
                    </div>
                    <Button
                      type="button"
                      variant="outline"
                      size="xs"
                      onClick={() => field.pushValue({ key: "", value: "" })}
                    >
                      <PlusIcon className="size-3.5" />
                      <span>Add header</span>
                    </Button>
                  </div>
                  {field.state.value.length === 0 ? (
                    <p className="text-xs text-muted-foreground">No custom OTLP headers.</p>
                  ) : (
                    <div className="space-y-2">
                      {field.state.value.map((_, idx) => (
                        <div key={idx} className="flex items-center gap-2">
                          <form.Field name={`otlpHeaders[${idx}].key`}>
                            {(sub) => (
                              <Input
                                value={sub.state.value}
                                onChange={(e) => sub.handleChange(e.target.value)}
                                placeholder="Authorization"
                                className="font-mono"
                              />
                            )}
                          </form.Field>
                          <form.Field name={`otlpHeaders[${idx}].value`}>
                            {(sub) => (
                              <Input
                                value={sub.state.value}
                                onChange={(e) => sub.handleChange(e.target.value)}
                                placeholder="Bearer ${OTEL_EXPORTER_OTLP_AUTH}"
                                className="font-mono"
                              />
                            )}
                          </form.Field>
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-sm"
                            aria-label="Remove header"
                            onClick={() => field.removeValue(idx)}
                          >
                            <TrashIcon className="size-4 text-muted-foreground hover:text-destructive" />
                          </Button>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )}
            </form.Field>
          </FieldGroup>
        </CardContent>
      </Card>

      {/* Storage & Retention */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Storage & Retention</CardTitle>
          <CardDescription>
            Opt-in SQLite retention for per-profile <code>state.db</code> (disabled by default).
            Purged messages are removed from full-text search; usage analytics (<code>runs</code>{" "}
            and <code>tool_executions</code>) are kept when only pruning <code>run_events</code>.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <form.Field name="retentionEnabled">
              {(field) => (
                <Field orientation="horizontal" className="items-center justify-between">
                  <FieldContent>
                    <FieldLabel htmlFor="retention-enabled">Enable automatic retention</FieldLabel>
                    <FieldDescription>
                      Runs during the 5-minute maintenance pass. Never touches active runs.
                    </FieldDescription>
                  </FieldContent>
                  <Switch
                    id="retention-enabled"
                    checked={field.state.value}
                    onCheckedChange={(checked) => field.handleChange(checked)}
                  />
                </Field>
              )}
            </form.Field>

            <div className="grid gap-4 sm:grid-cols-3">
              <form.Field name="retentionArchivedDays">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="retention-archived-days">
                      Archived sessions (days)
                    </FieldLabel>
                    <Input
                      id="retention-archived-days"
                      type="number"
                      min={0}
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="Keep forever"
                      className="font-mono"
                    />
                  </Field>
                )}
              </form.Field>

              <form.Field name="retentionInactiveDays">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="retention-inactive-days">
                      Inactive sessions (days)
                    </FieldLabel>
                    <Input
                      id="retention-inactive-days"
                      type="number"
                      min={0}
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="Keep forever"
                      className="font-mono"
                    />
                  </Field>
                )}
              </form.Field>

              <form.Field name="retentionRunEventsDays">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="retention-run-events-days">
                      Finished run events (days)
                    </FieldLabel>
                    <Input
                      id="retention-run-events-days"
                      type="number"
                      min={0}
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="Keep forever"
                      className="font-mono"
                    />
                  </Field>
                )}
              </form.Field>
            </div>

            <div className="grid gap-4 sm:grid-cols-2">
              <form.Field name="retentionVacuum">
                {(field) => (
                  <Field orientation="horizontal" className="items-center justify-between">
                    <FieldContent>
                      <FieldLabel htmlFor="retention-vacuum">
                        Reclaim free pages (vacuum)
                      </FieldLabel>
                      <FieldDescription>
                        Runs incremental vacuum when freelist exceeds 256 pages (~1 MiB).
                      </FieldDescription>
                    </FieldContent>
                    <Switch
                      id="retention-vacuum"
                      checked={field.state.value}
                      onCheckedChange={(checked) => field.handleChange(checked)}
                    />
                  </Field>
                )}
              </form.Field>

              <form.Field name="storageAutoVacuumMigrate">
                {(field) => (
                  <Field orientation="horizontal" className="items-center justify-between">
                    <FieldContent>
                      <FieldLabel htmlFor="storage-autovacuum-migrate">
                        Auto-migrate to incremental vacuum
                      </FieldLabel>
                      <FieldDescription>
                        One-shot VACUUM when opening legacy databases without incremental vacuum.
                      </FieldDescription>
                    </FieldContent>
                    <Switch
                      id="storage-autovacuum-migrate"
                      checked={field.state.value}
                      onCheckedChange={(checked) => field.handleChange(checked)}
                    />
                  </Field>
                )}
              </form.Field>
            </div>
          </FieldGroup>
        </CardContent>
      </Card>

      <div className="flex justify-end">
        <Button type="submit" disabled={isSaving}>
          <FloppyDiskIcon className="size-4" />
          <span>{isSaving ? "Saving..." : "Save & reload global config"}</span>
        </Button>
      </div>
    </form>
  )
}
