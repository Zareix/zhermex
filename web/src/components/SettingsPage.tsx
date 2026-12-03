import {
  BellIcon,
  ChartBarIcon,
  CheckIcon,
  CodeIcon,
  CopyIcon,
  FloppyDiskIcon,
  GlobeIcon,
  KeyIcon,
  PaperPlaneTiltIcon,
  PlugsConnectedIcon,
  PlusIcon,
  SlidersHorizontalIcon,
  TrashIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react"
import { useForm } from "@tanstack/react-form"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import { type FormEvent, useEffect, useState } from "react"

import { McpSettingsTab } from "@/components/McpSettingsTab"
import { ProviderModelField } from "@/components/ModelSelector"
import { ObservabilityTab } from "@/components/ObservabilityTab"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Field, FieldContent, FieldGroup, FieldLabel } from "@/components/ui/field"
import { FieldHint } from "@/components/ui/field-hint"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Separator } from "@/components/ui/separator"
import { Skeleton } from "@/components/ui/skeleton"
import { Switch } from "@/components/ui/switch"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { Textarea } from "@/components/ui/textarea"
import { WebSettingsTab } from "@/components/WebSettingsTab"
import {
  ApiClientError,
  type ConfigResponse,
  type GlobalConfig,
  type LogFormat,
  type NotifierConfig,
  type OtlpProtocol,
  type ProfileConfig,
  type ProviderConfig,
  api,
} from "@/lib/api"

export const SETTINGS_TABS = [
  "profile",
  "web",
  "mcp",
  "global",
  "observability",
  "tokens",
  "yaml",
] as const
export type SettingsTab = (typeof SETTINGS_TABS)[number]

export function isSettingsTab(value: string): value is SettingsTab {
  return (SETTINGS_TABS as readonly string[]).includes(value)
}

interface EnvRow {
  key: string
  value: string
}

interface ProfileFormValues {
  modelProvider: string
  modelName: string
  temperature: string
  maxTokens: string
  useVisionOverride: boolean
  visionProvider: string
  visionModelName: string
  compactionThreshold: number
  defaultNotifier: string
  onLongRunSecs: string
  onCronFailure: boolean
  envRows: EnvRow[]
}

function profileToFormValues(p: ProfileConfig): ProfileFormValues {
  return {
    modelProvider: p.model.provider,
    modelName: p.model.name,
    temperature: p.model.temperature != null ? String(p.model.temperature) : "",
    maxTokens: p.model.max_tokens != null ? String(p.model.max_tokens) : "",
    useVisionOverride: p.vision_model != null,
    visionProvider: p.vision_model?.provider ?? p.model.provider,
    visionModelName: p.vision_model?.name ?? p.model.name,
    compactionThreshold: p.context.compaction_threshold_tokens,
    defaultNotifier: p.notifications.default_notifier ?? "__none__",
    onLongRunSecs:
      p.notifications.on_long_run_secs != null ? String(p.notifications.on_long_run_secs) : "",
    onCronFailure: p.notifications.on_cron_failure,
    envRows: Object.entries(p.env).map(([key, value]) => ({ key, value })),
  }
}

function formValuesToProfile(v: ProfileFormValues, base: ProfileConfig): ProfileConfig {
  const temp = v.temperature.trim() === "" ? null : Number(v.temperature)
  const maxTokens = v.maxTokens.trim() === "" ? null : Number(v.maxTokens)
  const longRunSecs = v.onLongRunSecs.trim() === "" ? null : Number(v.onLongRunSecs)

  const env: Record<string, string> = {}
  for (const row of v.envRows) {
    const k = row.key.trim()
    if (k) env[k] = row.value
  }

  return {
    ...base,
    model: {
      provider: v.modelProvider,
      name: v.modelName.trim(),
      temperature: temp !== null && !Number.isNaN(temp) ? temp : null,
      max_tokens: maxTokens !== null && !Number.isNaN(maxTokens) ? maxTokens : null,
    },
    vision_model: v.useVisionOverride
      ? {
          provider: v.visionProvider,
          name: v.visionModelName.trim(),
          temperature: 0.3,
          max_tokens: 4096,
        }
      : null,
    context: {
      compaction_threshold_tokens: Number(v.compactionThreshold) || 100000,
    },
    notifications: {
      default_notifier: v.defaultNotifier === "__none__" ? null : v.defaultNotifier,
      on_long_run_secs: longRunSecs !== null && !Number.isNaN(longRunSecs) ? longRunSecs : null,
      on_cron_failure: v.onCronFailure,
    },
    env,
  }
}

function ProfileSettingsForm({
  data,
  onSave,
  isSaving,
}: {
  data: ConfigResponse
  onSave: (profile: ProfileConfig) => Promise<void>
  isSaving: boolean
}) {
  const form = useForm({
    defaultValues: profileToFormValues(data.profile),
    onSubmit: async ({ value }) => {
      await onSave(formValuesToProfile(value, data.profile))
    },
  })

  const providerOptions = Array.from(
    new Set([...data.providers, data.profile.model.provider].filter(Boolean)),
  )
  const notifierOptions = Array.from(
    new Set([...data.notifiers, data.profile.notifications.default_notifier ?? ""].filter(Boolean)),
  )
  const notifierItems: Record<string, string> = {
    __none__: "None (disabled)",
    ...Object.fromEntries(notifierOptions.map((n) => [n, n])),
  }

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault()
        e.stopPropagation()
        void form.handleSubmit()
      }}
      className="space-y-4"
    >
      {/* Model Card */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Model & Vision</CardTitle>
          <CardDescription>
            Primary inference model and optional dedicated vision model for this profile.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <div className="grid gap-4 sm:grid-cols-2">
              <form.Field name="modelProvider">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="model-provider">Provider</FieldLabel>
                    <Select
                      value={field.state.value}
                      onValueChange={(val) => val && field.handleChange(val)}
                    >
                      <SelectTrigger id="model-provider" className="w-full">
                        <SelectValue placeholder="Select provider" />
                      </SelectTrigger>
                      <SelectContent>
                        {providerOptions.map((p) => (
                          <SelectItem key={p} value={p}>
                            {p}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </Field>
                )}
              </form.Field>

              <form.Subscribe selector={(s) => s.values.modelProvider}>
                {(activeProvider) => (
                  <form.Field name="modelName">
                    {(field) => (
                      <Field>
                        <FieldLabel htmlFor="model-name">Default model</FieldLabel>
                        <ProviderModelField
                          id="model-name"
                          provider={activeProvider}
                          value={field.state.value}
                          onBlur={field.handleBlur}
                          onChange={(val) => field.handleChange(val)}
                          placeholder="deepseek-v4.1-flash"
                        />
                      </Field>
                    )}
                  </form.Field>
                )}
              </form.Subscribe>
            </div>

            <div className="grid gap-4 sm:grid-cols-3">
              <form.Field name="temperature">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="model-temp">Temperature</FieldLabel>
                    <Input
                      id="model-temp"
                      type="number"
                      step="any"
                      min="0"
                      max="2"
                      value={field.state.value}
                      onBlur={field.handleBlur}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="0.7"
                    />
                  </Field>
                )}
              </form.Field>

              <form.Field name="maxTokens">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="model-max-tokens">Max output tokens</FieldLabel>
                    <Input
                      id="model-max-tokens"
                      type="number"
                      min="256"
                      value={field.state.value}
                      onBlur={field.handleBlur}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="8192"
                    />
                  </Field>
                )}
              </form.Field>

              <form.Field name="compactionThreshold">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="compact-tokens">Compaction tokens</FieldLabel>
                    <Input
                      id="compact-tokens"
                      type="number"
                      min="10000"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(Number(e.target.value))}
                    />
                  </Field>
                )}
              </form.Field>
            </div>

            <Separator />

            <form.Field name="useVisionOverride">
              {(field) => (
                <Field orientation="horizontal" className="justify-between">
                  <FieldContent>
                    <FieldLabel
                      htmlFor="vision-override"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Dedicated vision model</span>
                      <FieldHint>
                        Override the model used by <code>vision_analyze</code>.
                      </FieldHint>
                    </FieldLabel>
                  </FieldContent>
                  <Switch
                    id="vision-override"
                    checked={field.state.value}
                    onCheckedChange={(checked) => field.handleChange(checked)}
                  />
                </Field>
              )}
            </form.Field>

            <form.Subscribe selector={(s) => s.values.useVisionOverride}>
              {(useVision) =>
                useVision ? (
                  <div className="grid gap-4 sm:grid-cols-2">
                    <form.Field name="visionProvider">
                      {(field) => (
                        <Field>
                          <FieldLabel htmlFor="vision-provider">Vision provider</FieldLabel>
                          <Select
                            value={field.state.value}
                            onValueChange={(val) => val && field.handleChange(val)}
                          >
                            <SelectTrigger id="vision-provider" className="w-full">
                              <SelectValue />
                            </SelectTrigger>
                            <SelectContent>
                              {providerOptions.map((p) => (
                                <SelectItem key={p} value={p}>
                                  {p}
                                </SelectItem>
                              ))}
                            </SelectContent>
                          </Select>
                        </Field>
                      )}
                    </form.Field>
                    <form.Subscribe selector={(s) => s.values.visionProvider}>
                      {(activeVisionProvider) => (
                        <form.Field name="visionModelName">
                          {(field) => (
                            <Field>
                              <FieldLabel htmlFor="vision-model-name">Vision model</FieldLabel>
                              <ProviderModelField
                                id="vision-model-name"
                                provider={activeVisionProvider}
                                value={field.state.value}
                                onBlur={field.handleBlur}
                                onChange={(val) => field.handleChange(val)}
                              />
                            </Field>
                          )}
                        </form.Field>
                      )}
                    </form.Subscribe>
                  </div>
                ) : null
              }
            </form.Subscribe>
          </FieldGroup>
        </CardContent>
      </Card>

      {/* Notifications & Env Card */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Notifications & Environment</CardTitle>
          <CardDescription>
            Push notification rules (Bark/webhooks) and profile-scoped environment variables.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <div className="grid gap-4 sm:grid-cols-2">
              <form.Field name="defaultNotifier">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="default-notifier">Default notifier</FieldLabel>
                    <Select
                      value={field.state.value}
                      items={notifierItems}
                      onValueChange={(val) => val && field.handleChange(val)}
                    >
                      <SelectTrigger id="default-notifier" className="w-full">
                        <SelectValue placeholder="None (disabled)" />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="__none__">None (disabled)</SelectItem>
                        {notifierOptions.map((n) => (
                          <SelectItem key={n} value={n}>
                            {n}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </Field>
                )}
              </form.Field>
              <form.Field name="onLongRunSecs">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="long-run-secs">Notify on long runs (s)</FieldLabel>
                    <Input
                      id="long-run-secs"
                      type="number"
                      min="0"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="60 (empty to disable)"
                    />
                  </Field>
                )}
              </form.Field>
            </div>

            <form.Field name="onCronFailure">
              {(field) => (
                <Field orientation="horizontal" className="justify-between">
                  <FieldContent>
                    <FieldLabel htmlFor="cron-failure" className="inline-flex items-center gap-1.5">
                      <span>Notify on cron failure</span>
                      <FieldHint>
                        Automatically push an alert if a scheduled prompt or script fails.
                      </FieldHint>
                    </FieldLabel>
                  </FieldContent>
                  <Switch
                    id="cron-failure"
                    checked={field.state.value}
                    onCheckedChange={(checked) => field.handleChange(checked)}
                  />
                </Field>
              )}
            </form.Field>

            <Separator />

            <form.Field name="envRows" mode="array">
              {(field) => (
                <div className="space-y-2.5">
                  <div className="flex items-center justify-between">
                    <div className="inline-flex items-center gap-1.5">
                      <p className="text-sm font-medium">Profile environment variables</p>
                      <FieldHint>
                        Passed to <code>terminal</code> and <code>execute_code</code>. Supports{" "}
                        <code>{"${ENV_VAR}"}</code>.
                      </FieldHint>
                    </div>
                    <Button
                      type="button"
                      variant="outline"
                      size="xs"
                      onClick={() => field.pushValue({ key: "", value: "" })}
                    >
                      <PlusIcon className="size-3.5" />
                      <span>Add var</span>
                    </Button>
                  </div>

                  {field.state.value.length === 0 ? (
                    <p className="text-xs text-muted-foreground">No custom profile variables.</p>
                  ) : (
                    <div className="space-y-2">
                      {field.state.value.map((_, idx) => (
                        <div key={idx} className="flex items-center gap-2">
                          <form.Field name={`envRows[${idx}].key`}>
                            {(sub) => (
                              <Input
                                value={sub.state.value}
                                onChange={(e) => sub.handleChange(e.target.value)}
                                placeholder="KEY"
                                className="font-mono"
                              />
                            )}
                          </form.Field>
                          <form.Field name={`envRows[${idx}].value`}>
                            {(sub) => (
                              <Input
                                value={sub.state.value}
                                onChange={(e) => sub.handleChange(e.target.value)}
                                placeholder="value or ${ENV_VAR}"
                                className="font-mono"
                              />
                            )}
                          </form.Field>
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-sm"
                            aria-label="Remove variable"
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

      <div className="flex justify-end">
        <Button type="submit" disabled={isSaving}>
          <FloppyDiskIcon className="size-4" />
          <span>{isSaving ? "Saving..." : "Save profile settings"}</span>
        </Button>
      </div>
    </form>
  )
}

interface ProviderRow {
  name: string
  base_url: string
  api_key: string
  default_headers: Record<string, string>
}

interface NotifierRow {
  name: string
  method: string
  url: string
  body_template: string
  headers: Record<string, string>
}

const LOG_FORMAT_ITEMS: Record<LogFormat, string> = {
  compact: "Compact (text)",
  json: "JSON (structured)",
}

const OTLP_PROTOCOL_ITEMS: Record<OtlpProtocol, string> = {
  http_protobuf: "HTTP / Protobuf",
  grpc: "gRPC",
}

interface GlobalFormValues {
  bind: string
  cookieSecure: boolean
  sessionTtlDays: number
  logFormat: LogFormat
  providers: ProviderRow[]
  notifiers: NotifierRow[]
  otlpEnabled: boolean
  otlpEndpoint: string
  otlpProtocol: OtlpProtocol
  otlpServiceName: string
  otlpCaptureContent: boolean
  otlpHeaders: EnvRow[]
}

function globalToFormValues(g: GlobalConfig): GlobalFormValues {
  const { otlp } = g.observability
  return {
    bind: g.server.bind,
    cookieSecure: g.server.cookie_secure,
    sessionTtlDays: g.server.session_ttl_days,
    logFormat: g.server.log_format,
    providers: Object.entries(g.providers).map(([name, cfg]) => ({
      name,
      base_url: cfg.base_url,
      api_key: cfg.api_key,
      default_headers: cfg.default_headers,
    })),
    notifiers: Object.entries(g.notifiers).map(([name, cfg]) => ({
      name,
      method: cfg.method || "POST",
      url: cfg.url,
      body_template: cfg.body_template ?? "",
      headers: cfg.headers,
    })),
    otlpEnabled: otlp.enabled,
    otlpEndpoint: otlp.endpoint,
    otlpProtocol: otlp.protocol,
    otlpServiceName: otlp.service_name,
    otlpCaptureContent: otlp.capture_content,
    otlpHeaders: Object.entries(otlp.headers).map(([key, value]) => ({ key, value })),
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
    notifiers[key] = {
      kind: "webhook",
      method: n.method || "POST",
      url: n.url.trim(),
      headers: n.headers,
      body_template: n.body_template.trim() === "" ? null : n.body_template,
    }
  }

  const otlpHeaders: Record<string, string> = {}
  for (const row of v.otlpHeaders) {
    const key = row.key.trim()
    if (key) otlpHeaders[key] = row.value
  }

  return {
    server: {
      bind: v.bind.trim() || "127.0.0.1:8787",
      cookie_secure: v.cookieSecure,
      session_ttl_days: Number(v.sessionTtlDays) || 30,
      log_format: v.logFormat,
    },
    providers,
    notifiers,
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

const BARK_TEMPLATE = `{
  "title": {{title | json}},
  "body": {{body | json}},
  "group": {{group | json}},
  "sound": "minuet"
}`

function GlobalSettingsForm({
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

      {/* Notifiers / Bark */}
      <Card>
        <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-2">
          <div>
            <CardTitle className="text-base">Notifiers (Bark & Webhooks)</CardTitle>
            <CardDescription>
              Configure push webhooks for long-running tasks, crons, and the <code>notify</code>{" "}
              tool.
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
                      name: "bark",
                      method: "POST",
                      url: "${BARK_WEBHOOK_URL}",
                      headers: { "Content-Type": "application/json" },
                      body_template: BARK_TEMPLATE,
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
                      method: "POST",
                      url: "",
                      headers: { "Content-Type": "application/json" },
                      body_template: "",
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
                  No notifiers yet. Click <strong>Add Bark preset</strong> to wire up Bark in one
                  click.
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
                          webhook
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
                          </Field>
                        )}
                      </form.Field>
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

      <div className="flex justify-end">
        <Button type="submit" disabled={isSaving}>
          <FloppyDiskIcon className="size-4" />
          <span>{isSaving ? "Saving..." : "Save & reload global config"}</span>
        </Button>
      </div>
    </form>
  )
}

export function SettingsPage({ tab = "profile" }: { tab?: SettingsTab }) {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const [profileYaml, setProfileYaml] = useState("")
  const [globalYaml, setGlobalYaml] = useState("")
  const [yamlScope, setYamlScope] = useState<"profile" | "global">("profile")
  const [statusMsg, setStatusMsg] = useState<string | null>(null)
  const [errorMsg, setErrorMsg] = useState<string | null>(null)

  // Tokens state
  const [tokenLabel, setTokenLabel] = useState("")
  const [newlyCreatedToken, setNewlyCreatedToken] = useState<string | null>(null)
  const [copiedToken, setCopiedToken] = useState(false)

  const configQuery = useQuery({
    queryKey: ["config"],
    queryFn: api.getConfig,
  })

  const tokensQuery = useQuery({
    queryKey: ["auth-tokens"],
    queryFn: api.listTokens,
  })

  useEffect(() => {
    if (configQuery.data) {
      setProfileYaml(configQuery.data.profile_yaml)
      setGlobalYaml(configQuery.data.global_yaml)
    }
  }, [configQuery.data])

  const flashSuccess = (msg: string) => {
    setErrorMsg(null)
    setStatusMsg(msg)
    setTimeout(() => setStatusMsg(null), 3500)
  }

  const saveConfigMutation = useMutation({
    mutationFn: api.putConfig,
    onSuccess: (updated, vars) => {
      queryClient.setQueryData(["config"], updated)
      if (vars.scope === "global") {
        queryClient.invalidateQueries({ queryKey: ["provider-models"] })
      }
      flashSuccess(
        `Saved ${vars.scope === "global" ? "config.yaml" : "profile.yaml"} (validated & backed up).`,
      )
    },
    onError: (err) => {
      setStatusMsg(null)
      setErrorMsg(err instanceof ApiClientError ? err.message : "Failed to save config")
    },
  })

  const testNotifyMutation = useMutation({
    mutationFn: (notifier?: string) => api.testNotify({ notifier }),
    onSuccess: (res) => {
      flashSuccess(`Test notification sent via '${res.notifier}'.`)
    },
    onError: (err) => {
      setStatusMsg(null)
      setErrorMsg(err instanceof ApiClientError ? err.message : "Notification failed")
    },
  })

  const createTokenMutation = useMutation({
    mutationFn: () => api.createToken({ label: tokenLabel.trim() || "ios" }),
    onSuccess: (res) => {
      setTokenLabel("")
      setNewlyCreatedToken(res.token)
      setCopiedToken(false)
      queryClient.invalidateQueries({ queryKey: ["auth-tokens"] })
    },
    onError: (err) => {
      setErrorMsg(err instanceof ApiClientError ? err.message : "Failed to create token")
    },
  })

  const revokeTokenMutation = useMutation({
    mutationFn: (id: string) => api.revokeToken(id),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["auth-tokens"] })
    },
  })

  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-4 pb-[max(1rem,env(safe-area-inset-bottom))] md:p-6">
      <div className="mx-auto max-w-4xl space-y-4">
        <div>
          <h1 className="text-lg font-semibold tracking-tight md:text-xl">Settings</h1>
          <p className="text-xs text-muted-foreground">
            Structured configuration forms backed by validated YAML files (with automatic backups),
            Bark/webhook notifications, and Bearer API tokens.
          </p>
        </div>

        {errorMsg && (
          <Alert variant="destructive">
            <WarningCircleIcon className="size-4" />
            <AlertDescription>{errorMsg}</AlertDescription>
          </Alert>
        )}
        {statusMsg && (
          <Alert>
            <CheckIcon className="size-4" />
            <AlertDescription>{statusMsg}</AlertDescription>
          </Alert>
        )}

        <Tabs
          value={tab}
          onValueChange={(next) => {
            if (typeof next === "string" && isSettingsTab(next) && next !== tab) {
              navigate({ to: "/settings/$tab", params: { tab: next } })
            }
          }}
        >
          <TabsList className="grid h-auto! w-full grid-cols-2 sm:grid-cols-3 lg:inline-flex lg:h-8! lg:w-auto">
            <TabsTrigger value="profile">
              <SlidersHorizontalIcon className="size-3.5" />
              <span>Agent & Profile</span>
            </TabsTrigger>
            <TabsTrigger value="web">
              <GlobeIcon className="size-3.5" />
              <span>Web</span>
            </TabsTrigger>
            <TabsTrigger value="mcp">
              <PlugsConnectedIcon className="size-3.5" />
              <span>MCP</span>
            </TabsTrigger>
            <TabsTrigger value="global">
              <BellIcon className="size-3.5" />
              <span>Providers & Notifiers</span>
            </TabsTrigger>
            <TabsTrigger value="observability">
              <ChartBarIcon className="size-3.5" />
              <span>Usage & Health</span>
            </TabsTrigger>
            <TabsTrigger value="tokens">
              <KeyIcon className="size-3.5" />
              <span>API Tokens</span>
            </TabsTrigger>
            <TabsTrigger value="yaml">
              <CodeIcon className="size-3.5" />
              <span>Raw YAML</span>
            </TabsTrigger>
          </TabsList>

          <TabsContent value="profile" className="mt-4">
            {configQuery.isLoading || !configQuery.data ? (
              <Skeleton className="h-96 w-full rounded-xl" />
            ) : (
              <ProfileSettingsForm
                key={configQuery.data.profile_yaml}
                data={configQuery.data}
                isSaving={saveConfigMutation.isPending}
                onSave={async (profile) => {
                  await saveConfigMutation.mutateAsync({ scope: "profile", profile })
                }}
              />
            )}
          </TabsContent>

          <TabsContent value="web" className="mt-4">
            {configQuery.isLoading || !configQuery.data ? (
              <Skeleton className="h-96 w-full rounded-xl" />
            ) : (
              <WebSettingsTab
                key={configQuery.data.profile_yaml}
                data={configQuery.data}
                isSaving={saveConfigMutation.isPending}
                onSave={async (profile) => {
                  await saveConfigMutation.mutateAsync({ scope: "profile", profile })
                }}
              />
            )}
          </TabsContent>

          <TabsContent value="mcp" className="mt-4">
            {configQuery.isLoading || !configQuery.data ? (
              <Skeleton className="h-96 w-full rounded-xl" />
            ) : (
              <McpSettingsTab
                key={configQuery.data.profile_yaml}
                data={configQuery.data}
                isSaving={saveConfigMutation.isPending}
                onSaveProfile={async (profile) => {
                  await saveConfigMutation.mutateAsync({ scope: "profile", profile })
                }}
                onFlash={flashSuccess}
                onError={(msg) => {
                  setStatusMsg(null)
                  setErrorMsg(msg)
                }}
              />
            )}
          </TabsContent>

          <TabsContent value="global" className="mt-4">
            {configQuery.isLoading || !configQuery.data ? (
              <Skeleton className="h-96 w-full rounded-xl" />
            ) : (
              <GlobalSettingsForm
                key={configQuery.data.global_yaml}
                data={configQuery.data}
                isSaving={saveConfigMutation.isPending}
                isTestingNotify={testNotifyMutation.isPending}
                onTestNotify={(name) => testNotifyMutation.mutate(name)}
                onSave={async (global) => {
                  await saveConfigMutation.mutateAsync({ scope: "global", global })
                }}
              />
            )}
          </TabsContent>

          <TabsContent value="observability" className="mt-4">
            <ObservabilityTab />
          </TabsContent>

          <TabsContent value="tokens" className="mt-4 space-y-4">
            <Card>
              <CardHeader>
                <CardTitle className="text-base">Create API Token</CardTitle>
                <CardDescription>
                  Issue an opaque Bearer token (<code>Authorization: Bearer zmx_...</code>) for iOS
                  or scripts.
                </CardDescription>
              </CardHeader>
              <CardContent className="space-y-3">
                <form
                  className="flex flex-wrap items-end gap-2"
                  onSubmit={(e: FormEvent) => {
                    e.preventDefault()
                    createTokenMutation.mutate()
                  }}
                >
                  <div className="min-w-48 flex-1 space-y-1.5">
                    <Label htmlFor="token-label">Label</Label>
                    <Input
                      id="token-label"
                      value={tokenLabel}
                      onChange={(e) => setTokenLabel(e.target.value)}
                      placeholder="iPhone 16 Pro"
                    />
                  </div>
                  <Button type="submit" size="sm" disabled={createTokenMutation.isPending}>
                    <PlusIcon className="size-4" />
                    <span>Generate token</span>
                  </Button>
                </form>

                {newlyCreatedToken && (
                  <div className="flex items-center justify-between gap-2 rounded-lg border border-primary/40 bg-primary/10 px-3 py-2 text-xs">
                    <code className="truncate font-mono">{newlyCreatedToken}</code>
                    <Button
                      size="xs"
                      variant="secondary"
                      onClick={() => {
                        navigator.clipboard.writeText(newlyCreatedToken)
                        setCopiedToken(true)
                        setTimeout(() => setCopiedToken(false), 2000)
                      }}
                    >
                      {copiedToken ? (
                        <CheckIcon className="size-3.5" />
                      ) : (
                        <CopyIcon className="size-3.5" />
                      )}
                      <span>{copiedToken ? "Copied" : "Copy"}</span>
                    </Button>
                  </div>
                )}
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle className="text-base">Active Sessions & Tokens</CardTitle>
              </CardHeader>
              <CardContent className="space-y-2">
                {(tokensQuery.data ?? []).map((tok) => (
                  <div
                    key={tok.id}
                    className="flex items-center justify-between gap-2 rounded-lg border border-border px-3 py-2 text-xs"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-2 font-medium">
                        <KeyIcon className="size-3.5 text-muted-foreground" />
                        <span className="truncate">{tok.label}</span>
                        {tok.expires_at ? (
                          <Badge variant="outline" className="font-mono text-[10px]">
                            exp {tok.expires_at.slice(0, 10)}
                          </Badge>
                        ) : (
                          <Badge variant="secondary" className="text-[10px]">
                            never expires
                          </Badge>
                        )}
                      </div>
                      <p className="mt-0.5 text-[11px] text-muted-foreground">
                        Created {tok.created_at.slice(0, 10)}
                        {tok.last_used_at ? ` · Last used ${tok.last_used_at.slice(0, 10)}` : ""}
                      </p>
                    </div>
                    <Button
                      variant="ghost"
                      size="icon-sm"
                      title="Revoke token"
                      onClick={() => revokeTokenMutation.mutate(tok.id)}
                    >
                      <TrashIcon className="size-4 text-muted-foreground hover:text-destructive" />
                    </Button>
                  </div>
                ))}
              </CardContent>
            </Card>
          </TabsContent>

          <TabsContent value="yaml" className="mt-4">
            <Card>
              <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <Button
                    type="button"
                    size="xs"
                    variant={yamlScope === "profile" ? "default" : "outline"}
                    onClick={() => setYamlScope("profile")}
                  >
                    profile.yaml
                  </Button>
                  <Button
                    type="button"
                    size="xs"
                    variant={yamlScope === "global" ? "default" : "outline"}
                    onClick={() => setYamlScope("global")}
                  >
                    config.yaml
                  </Button>
                </div>
                <Button
                  size="sm"
                  disabled={saveConfigMutation.isPending}
                  onClick={() =>
                    saveConfigMutation.mutate({
                      scope: yamlScope,
                      yaml: yamlScope === "profile" ? profileYaml : globalYaml,
                    })
                  }
                >
                  <FloppyDiskIcon className="size-4" />
                  <span>Save {yamlScope === "profile" ? "profile.yaml" : "config.yaml"}</span>
                </Button>
              </CardHeader>
              <CardContent>
                <Textarea
                  value={yamlScope === "profile" ? profileYaml : globalYaml}
                  onChange={(e) =>
                    yamlScope === "profile"
                      ? setProfileYaml(e.target.value)
                      : setGlobalYaml(e.target.value)
                  }
                  rows={18}
                  className="min-h-80 font-mono text-base md:text-xs"
                />
              </CardContent>
            </Card>
          </TabsContent>
        </Tabs>
      </div>
    </div>
  )
}
