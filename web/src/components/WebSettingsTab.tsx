import { PlusIcon, TrashIcon } from "@phosphor-icons/react"
import { useForm } from "@tanstack/react-form"

import { SettingsSaveBar } from "@/components/settings/SettingsSaveBar"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Field, FieldGroup, FieldLabel } from "@/components/ui/field"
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
import type { ConfigResponse, ProfileConfig } from "@/lib/api"

interface HeaderRow {
  key: string
  value: string
}

interface WebFormValues {
  webFetchProvider: "builtin" | "command" | "none"
  webFetchCommand: string
  webFetchArgs: string
  webSearchProvider: "none" | "builtin" | "http" | "command"
  webSearchMethod: "GET" | "POST"
  webSearchUrl: string
  webSearchHeaders: HeaderRow[]
  webSearchBodyTemplate: string
  webSearchCommand: string
  webSearchArgs: string
}

const WEB_FETCH_PROVIDER_ITEMS: Record<WebFormValues["webFetchProvider"], string> = {
  builtin: "Built-in",
  command: "Custom command",
  none: "Disabled",
}

const WEB_SEARCH_PROVIDER_ITEMS: Record<WebFormValues["webSearchProvider"], string> = {
  builtin: "Built-in",
  http: "HTTP endpoint",
  command: "Custom command",
  none: "Disabled",
}

const HTTP_METHOD_ITEMS: Record<WebFormValues["webSearchMethod"], string> = {
  GET: "GET",
  POST: "POST",
}

interface HttpSearchPreset {
  label: string
  method: "GET" | "POST"
  url: string
  headers: HeaderRow[]
  bodyTemplate: string
}

const HTTP_SEARCH_PRESETS: HttpSearchPreset[] = [
  {
    label: "SearXNG",
    method: "GET",
    url: "https://searx.example.com/search?q=${QUERY}&format=json",
    headers: [],
    bodyTemplate: "",
  },
  {
    label: "Brave Search",
    method: "GET",
    url: "https://api.search.brave.com/res/v1/web/search?q=${QUERY}&count=${LIMIT}",
    headers: [{ key: "X-Subscription-Token", value: "${BRAVE_API_KEY}" }],
    bodyTemplate: "",
  },
  {
    label: "Tavily",
    method: "POST",
    url: "https://api.tavily.com/search",
    headers: [
      { key: "Content-Type", value: "application/json" },
      { key: "Authorization", value: "Bearer ${TAVILY_API_KEY}" },
    ],
    bodyTemplate: '{\n  "query": "${QUERY}",\n  "max_results": ${LIMIT}\n}',
  },
  {
    label: "Serper",
    method: "POST",
    url: "https://google.serper.dev/search",
    headers: [
      { key: "Content-Type", value: "application/json" },
      { key: "X-API-KEY", value: "${SERPER_API_KEY}" },
    ],
    bodyTemplate: '{\n  "q": "${QUERY}",\n  "num": ${LIMIT}\n}',
  },
]

// Splits arguments on whitespace, keeping "quoted" and 'quoted' values whole.
function parseArgs(raw: string): string[] {
  const args: string[] = []
  let current = ""
  let quote: '"' | "'" | null = null
  let hasToken = false
  for (let i = 0; i < raw.length; i++) {
    const char = raw[i]
    if (quote === '"' && char === "\\" && i + 1 < raw.length) {
      current += raw[++i]
      hasToken = true
    } else if (quote) {
      if (char === quote) quote = null
      else current += char
    } else if (char === '"' || char === "'") {
      quote = char
      hasToken = true
    } else if (/\s/.test(char)) {
      if (hasToken) {
        args.push(current)
        current = ""
        hasToken = false
      }
    } else {
      current += char
      hasToken = true
    }
  }
  if (hasToken) args.push(current)
  return args
}

// Re-quotes multi-word arguments so a load/save round-trip does not split them.
function joinArgs(args: string[]): string {
  return args.map((arg) => (/[\s"']/.test(arg) ? JSON.stringify(arg) : arg)).join(" ")
}

function profileToWebFormValues(p: ProfileConfig): WebFormValues {
  const ws = p.tools.web_search
  const wf = p.tools.web_fetch
  const method = ws.method.toUpperCase() === "POST" ? "POST" : "GET"
  return {
    webFetchProvider: wf.provider,
    webFetchCommand: wf.command,
    webFetchArgs: joinArgs(wf.args),
    webSearchProvider: ws.provider,
    webSearchMethod: method,
    webSearchUrl: ws.url,
    webSearchHeaders: Object.entries(ws.headers).map(([key, value]) => ({ key, value })),
    webSearchBodyTemplate: ws.body_template ?? "",
    webSearchCommand: ws.command,
    webSearchArgs: joinArgs(ws.args),
  }
}

function webFormValuesToProfile(v: WebFormValues, base: ProfileConfig): ProfileConfig {
  const headers: Record<string, string> = {}
  for (const row of v.webSearchHeaders) {
    const k = row.key.trim()
    if (k) headers[k] = row.value
  }

  return {
    ...base,
    tools: {
      ...base.tools,
      web_fetch: {
        provider: v.webFetchProvider,
        command: v.webFetchCommand.trim(),
        args: parseArgs(v.webFetchArgs),
      },
      web_search: {
        provider: v.webSearchProvider,
        method: v.webSearchMethod,
        url: v.webSearchUrl.trim(),
        headers,
        body_template: v.webSearchBodyTemplate.trim() ? v.webSearchBodyTemplate : null,
        command: v.webSearchCommand.trim(),
        args: parseArgs(v.webSearchArgs),
      },
    },
  }
}

export function WebSettingsTab({
  data,
  onSave,
  isSaving,
}: {
  data: ConfigResponse
  onSave: (profile: ProfileConfig) => Promise<void>
  isSaving: boolean
}) {
  const form = useForm({
    defaultValues: profileToWebFormValues(data.profile),
    onSubmit: async ({ value }) => {
      await onSave(webFormValuesToProfile(value, data.profile))
    },
  })

  const applyHttpPreset = (preset: HttpSearchPreset) => {
    form.setFieldValue("webSearchMethod", preset.method)
    form.setFieldValue("webSearchUrl", preset.url)
    form.setFieldValue("webSearchHeaders", preset.headers)
    form.setFieldValue("webSearchBodyTemplate", preset.bodyTemplate)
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
      {/* Web Search Card */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Web Search</CardTitle>
          <CardDescription>
            Choose the backend provider for the agent's <code>web_search</code> tool.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <form.Field name="webSearchProvider">
              {(field) => (
                <Field>
                  <FieldLabel
                    htmlFor="web-search-provider"
                    className="inline-flex items-center gap-1.5"
                  >
                    <span>Web Search provider</span>
                    <FieldHint>
                      <code>builtin</code> queries DuckDuckGo HTML without keys; <code>http</code>{" "}
                      connects to SearXNG, Brave, Tavily, Serper or any custom endpoint;{" "}
                      <code>command</code> runs a local CLI; <code>none</code> disables it (e.g.
                      when using DonSeTch via MCP).
                    </FieldHint>
                  </FieldLabel>
                  <Select
                    value={field.state.value}
                    items={WEB_SEARCH_PROVIDER_ITEMS}
                    onValueChange={(val) => {
                      if (
                        val === "builtin" ||
                        val === "http" ||
                        val === "command" ||
                        val === "none"
                      ) {
                        field.handleChange(val)
                      }
                    }}
                  >
                    <SelectTrigger id="web-search-provider" className="w-full">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="builtin">Built-in</SelectItem>
                      <SelectItem value="http">HTTP endpoint</SelectItem>
                      <SelectItem value="command">Custom command</SelectItem>
                      <SelectItem value="none">Disabled</SelectItem>
                    </SelectContent>
                  </Select>
                </Field>
              )}
            </form.Field>

            <form.Subscribe
              selector={(s) => ({
                provider: s.values.webSearchProvider,
                method: s.values.webSearchMethod,
              })}
            >
              {({ provider, method }) =>
                provider === "http" ? (
                  <div className="space-y-4">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="text-xs text-muted-foreground">Presets:</span>
                      {HTTP_SEARCH_PRESETS.map((preset) => (
                        <Button
                          key={preset.label}
                          type="button"
                          variant="outline"
                          size="xs"
                          onClick={() => applyHttpPreset(preset)}
                        >
                          {preset.label}
                        </Button>
                      ))}
                    </div>

                    <div className="grid gap-4 sm:grid-cols-4">
                      <form.Field name="webSearchMethod">
                        {(field) => (
                          <Field>
                            <FieldLabel htmlFor="web-search-method">Method</FieldLabel>
                            <Select
                              value={field.state.value}
                              items={HTTP_METHOD_ITEMS}
                              onValueChange={(val) => {
                                if (val === "GET" || val === "POST") {
                                  field.handleChange(val)
                                }
                              }}
                            >
                              <SelectTrigger id="web-search-method" className="w-full">
                                <SelectValue />
                              </SelectTrigger>
                              <SelectContent>
                                <SelectItem value="GET">GET</SelectItem>
                                <SelectItem value="POST">POST</SelectItem>
                              </SelectContent>
                            </Select>
                          </Field>
                        )}
                      </form.Field>

                      <form.Field name="webSearchUrl">
                        {(field) => (
                          <Field className="sm:col-span-3">
                            <FieldLabel
                              htmlFor="web-search-url"
                              className="inline-flex items-center gap-1.5"
                            >
                              <span>URL template</span>
                              <FieldHint>
                                Supports <code>{"${QUERY}"}</code> (URL-encoded),{" "}
                                <code>{"${LIMIT}"}</code>, and <code>{"${ENV_VAR}"}</code>. For{" "}
                                <code>GET</code>, if <code>{"${QUERY}"}</code> is omitted,{" "}
                                <code>q=...</code> is appended automatically.
                              </FieldHint>
                            </FieldLabel>
                            <Input
                              id="web-search-url"
                              value={field.state.value}
                              onChange={(e) => field.handleChange(e.target.value)}
                              placeholder="https://searx.example.com/search?q=${QUERY}&format=json"
                              className="font-mono"
                            />
                          </Field>
                        )}
                      </form.Field>
                    </div>

                    <form.Field name="webSearchHeaders" mode="array">
                      {(field) => (
                        <div className="space-y-2">
                          <div className="flex items-center justify-between">
                            <div className="inline-flex items-center gap-1.5">
                              <p className="text-sm font-medium">HTTP Headers</p>
                              <FieldHint>
                                Supports <code>{"${ENV_VAR}"}</code> placeholders for API keys.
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
                            <p className="text-xs text-muted-foreground">No custom headers.</p>
                          ) : (
                            <div className="space-y-2">
                              {field.state.value.map((_, idx) => (
                                <div key={idx} className="flex items-center gap-2">
                                  <form.Field name={`webSearchHeaders[${idx}].key`}>
                                    {(sub) => (
                                      <Input
                                        value={sub.state.value}
                                        onChange={(e) => sub.handleChange(e.target.value)}
                                        placeholder="Authorization"
                                        className="font-mono"
                                      />
                                    )}
                                  </form.Field>
                                  <form.Field name={`webSearchHeaders[${idx}].value`}>
                                    {(sub) => (
                                      <Input
                                        value={sub.state.value}
                                        onChange={(e) => sub.handleChange(e.target.value)}
                                        placeholder="Bearer ${SEARCH_API_KEY}"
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
                                    <TrashIcon className="size-4 text-destructive" />
                                  </Button>
                                </div>
                              ))}
                            </div>
                          )}
                        </div>
                      )}
                    </form.Field>

                    {method === "POST" && (
                      <form.Field name="webSearchBodyTemplate">
                        {(field) => (
                          <Field>
                            <FieldLabel
                              htmlFor="web-search-body"
                              className="inline-flex items-center gap-1.5"
                            >
                              <span>POST Body template (JSON)</span>
                              <FieldHint>
                                <code>{"${QUERY}"}</code> is JSON-escaped automatically;{" "}
                                <code>{"${LIMIT}"}</code> and <code>{"${ENV_VAR}"}</code> are
                                interpolated.
                              </FieldHint>
                            </FieldLabel>
                            <Textarea
                              id="web-search-body"
                              rows={4}
                              value={field.state.value}
                              onChange={(e) => field.handleChange(e.target.value)}
                              placeholder={
                                '{\n  "query": "${QUERY}",\n  "max_results": ${LIMIT}\n}'
                              }
                              className="font-mono"
                            />
                          </Field>
                        )}
                      </form.Field>
                    )}
                  </div>
                ) : provider === "command" ? (
                  <div className="grid gap-4 sm:grid-cols-2">
                    <form.Field name="webSearchCommand">
                      {(field) => (
                        <Field>
                          <FieldLabel
                            htmlFor="web-search-command"
                            className="inline-flex items-center gap-1.5"
                          >
                            <span>Command</span>
                            <FieldHint>
                              Any CLI command. Supports <code>{"${QUERY}"}</code>,{" "}
                              <code>{"${LIMIT}"}</code>, or appends the query at the end. Exposes{" "}
                              <code>ZHERMEX_SEARCH_QUERY</code> and{" "}
                              <code>ZHERMEX_SEARCH_LIMIT</code>.
                            </FieldHint>
                          </FieldLabel>
                          <Input
                            id="web-search-command"
                            value={field.state.value}
                            onChange={(e) => field.handleChange(e.target.value)}
                            placeholder="ddgr --json -n ${LIMIT} ${QUERY}"
                            className="font-mono"
                          />
                        </Field>
                      )}
                    </form.Field>
                    <form.Field name="webSearchArgs">
                      {(field) => (
                        <Field>
                          <FieldLabel
                            htmlFor="web-search-args"
                            className="inline-flex items-center gap-1.5"
                          >
                            <span>Extra arguments (optional)</span>
                            <FieldHint>
                              Space-separated flags appended to the command (quotes supported).
                            </FieldHint>
                          </FieldLabel>
                          <Input
                            id="web-search-args"
                            value={field.state.value}
                            onChange={(e) => field.handleChange(e.target.value)}
                            placeholder="--json"
                            className="font-mono"
                          />
                        </Field>
                      )}
                    </form.Field>
                  </div>
                ) : null
              }
            </form.Subscribe>
          </FieldGroup>
        </CardContent>
      </Card>

      {/* Web Fetch Card */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Web Fetch</CardTitle>
          <CardDescription>
            Choose the backend provider for the agent's <code>web_fetch</code> tool.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <form.Field name="webFetchProvider">
              {(field) => (
                <Field>
                  <FieldLabel
                    htmlFor="web-fetch-provider"
                    className="inline-flex items-center gap-1.5"
                  >
                    <span>Web Fetch provider</span>
                    <FieldHint>
                      <code>builtin</code> uses native Rust HTTP extraction; <code>command</code>{" "}
                      runs any CLI tool (supports <code>{"${URL}"}</code> placeholder or appends the
                      URL at the end); <code>none</code> disables the built-in tool (e.g. when using
                      DonSeTch via MCP).
                    </FieldHint>
                  </FieldLabel>
                  <Select
                    value={field.state.value}
                    items={WEB_FETCH_PROVIDER_ITEMS}
                    onValueChange={(val) => {
                      if (val === "builtin" || val === "command" || val === "none") {
                        field.handleChange(val)
                      }
                    }}
                  >
                    <SelectTrigger id="web-fetch-provider" className="w-full">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="builtin">Built-in</SelectItem>
                      <SelectItem value="command">Custom command</SelectItem>
                      <SelectItem value="none">Disabled</SelectItem>
                    </SelectContent>
                  </Select>
                </Field>
              )}
            </form.Field>

            <form.Subscribe selector={(s) => s.values.webFetchProvider}>
              {(provider) =>
                provider === "command" ? (
                  <div className="grid gap-4 sm:grid-cols-2">
                    <form.Field name="webFetchCommand">
                      {(field) => (
                        <Field>
                          <FieldLabel
                            htmlFor="web-fetch-command"
                            className="inline-flex items-center gap-1.5"
                          >
                            <span>Command</span>
                            <FieldHint>
                              Any executable or multi-word command (e.g.{" "}
                              <code>{"defuddle parse ${URL} --md"}</code>,{" "}
                              <code>npx -y donsetch fetch</code>). Also exposes{" "}
                              <code>ZHERMEX_FETCH_URL</code>.
                            </FieldHint>
                          </FieldLabel>
                          <Input
                            id="web-fetch-command"
                            value={field.state.value}
                            onChange={(e) => field.handleChange(e.target.value)}
                            placeholder="curl -sL ${URL}"
                            className="font-mono"
                          />
                        </Field>
                      )}
                    </form.Field>
                    <form.Field name="webFetchArgs">
                      {(field) => (
                        <Field>
                          <FieldLabel
                            htmlFor="web-fetch-args"
                            className="inline-flex items-center gap-1.5"
                          >
                            <span>Extra arguments (optional)</span>
                            <FieldHint>
                              Space-separated flags appended to the command (quotes supported;
                              supports <code>{"${URL}"}</code> and <code>{"${ENV_VAR}"}</code>).
                            </FieldHint>
                          </FieldLabel>
                          <Input
                            id="web-fetch-args"
                            value={field.state.value}
                            onChange={(e) => field.handleChange(e.target.value)}
                            placeholder="--md"
                            className="font-mono"
                          />
                        </Field>
                      )}
                    </form.Field>
                  </div>
                ) : null
              }
            </form.Subscribe>
          </FieldGroup>
        </CardContent>
      </Card>

      <form.Subscribe selector={(s) => s.isDirty}>
        {(isDirty) => (
          <SettingsSaveBar
            isDirty={isDirty}
            isSaving={isSaving}
            onReset={() => form.reset()}
            label="Save web settings"
          />
        )}
      </form.Subscribe>
    </form>
  )
}
