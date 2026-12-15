import {
  BellIcon,
  CaretDownIcon,
  DeviceMobileIcon,
  PaperPlaneTiltIcon,
  PlusIcon,
  TrashIcon,
} from "@phosphor-icons/react"
import { useForm } from "@tanstack/react-form"

import { SettingsSaveBar } from "@/components/settings/SettingsSaveBar"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible"
import { Field, FieldDescription, FieldLabel } from "@/components/ui/field"
import { FieldHint } from "@/components/ui/field-hint"
import { Input } from "@/components/ui/input"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Textarea } from "@/components/ui/textarea"
import {
  type ConfigResponse,
  type GlobalConfig,
  type NotifierConfig,
  type NotifierKind,
  type NotifierLinkMode,
} from "@/lib/api"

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

const NOTIFIER_LINK_MODE_ITEMS: Record<NotifierLinkMode, string> = {
  web: "Web URL",
  app: "Native app (zhermex://)",
  none: "None",
}

const BARK_TEMPLATE = `{
  "title": {{title | json}},
  "body": {{body | json}},
  "group": {{group | json}},
  "sound": "minuet"{% if url %},
  "url": {{url | json}}{% endif %}
}`

function globalToNotifiers(g: GlobalConfig): NotifierRow[] {
  return Object.entries(g.notifiers).map(([name, cfg]) => ({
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
      cfg.apns?.sandbox === true ? "sandbox" : cfg.apns?.sandbox === false ? "production" : "auto",
  }))
}

function notifiersToRecord(rows: NotifierRow[]): Record<string, NotifierConfig> {
  const notifiers: Record<string, NotifierConfig> = {}
  for (const n of rows) {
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
  return notifiers
}

export function NotifiersSettingsSection({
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
    defaultValues: {
      notifiers: globalToNotifiers(data.global),
    },
    onSubmit: async ({ value }) => {
      await onSave({
        ...data.global,
        notifiers: notifiersToRecord(value.notifiers),
      })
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
                <div className="space-y-3">
                  {field.state.value.map((notif, idx) => {
                    const summary = notif.kind === "apns" ? notif.apns_bundle_id : notif.url
                    return (
                      <Collapsible
                        key={idx}
                        defaultOpen={field.state.value.length <= 2 || !notif.name}
                        className="rounded-lg border border-border bg-muted/20 p-3.5"
                      >
                        <div className="flex items-center justify-between gap-2">
                          <CollapsibleTrigger className="group/notif flex min-w-0 flex-1 cursor-pointer items-center gap-2 text-left outline-none">
                            <CaretDownIcon className="size-3.5 shrink-0 text-muted-foreground transition-transform group-aria-expanded/notif:rotate-180" />
                            <span className="truncate font-mono text-sm font-medium">
                              {notif.name || "Untitled notifier"}
                            </span>
                            <Badge variant="outline" className="shrink-0 font-mono text-[10px]">
                              {notif.kind}
                            </Badge>
                            {summary && (
                              <span className="min-w-0 truncate font-mono text-xs text-muted-foreground">
                                {summary}
                              </span>
                            )}
                          </CollapsibleTrigger>
                          <div className="flex shrink-0 items-center gap-1">
                            {notif.name && data.notifiers.includes(notif.name) && (
                              <Button
                                type="button"
                                variant="secondary"
                                size="xs"
                                disabled={isTestingNotify}
                                onClick={(e) => {
                                  e.stopPropagation()
                                  onTestNotify(notif.name)
                                }}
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
                              onClick={(e) => {
                                e.stopPropagation()
                                field.removeValue(idx)
                              }}
                            >
                              <TrashIcon className="size-3.5 text-muted-foreground hover:text-destructive" />
                            </Button>
                          </div>
                        </div>

                        <CollapsibleContent className="mt-3 space-y-3">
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
                                      Use an env var reference like{" "}
                                      <code>{"${APNS_PRIVATE_KEY}"}</code> (PEM or path to{" "}
                                      <code>AuthKey_*.p8</code>). Literal values are redacted on
                                      read.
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
                                        <code>Native app</code> opens <code>zhermex://</code> (iOS
                                        &amp; Desktop).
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
                                      <code>{"{{group | json}}"}</code>,{" "}
                                      <code>{"{{url | json}}"}</code>, and conditional blocks like{" "}
                                      <code>
                                        {'{% if url %}, "url": {{url | json}}{% endif %}'}
                                      </code>
                                      .
                                    </FieldDescription>
                                  </Field>
                                )}
                              </form.Field>
                            </>
                          )}
                        </CollapsibleContent>
                      </Collapsible>
                    )
                  })}
                </div>
              )
            }
          </form.Field>
        </CardContent>
      </Card>

      <form.Subscribe selector={(s) => s.isDirty}>
        {(isDirty) => (
          <SettingsSaveBar
            isDirty={isDirty}
            isSaving={isSaving}
            onReset={() => form.reset()}
            label="Save notifiers"
          />
        )}
      </form.Subscribe>
    </form>
  )
}
