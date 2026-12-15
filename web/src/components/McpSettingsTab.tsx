import {
  ArrowsClockwiseIcon,
  CaretRightIcon,
  PlugsConnectedIcon,
  PlusIcon,
  TrashIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react"
import { useForm } from "@tanstack/react-form"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { SettingsSaveBar } from "@/components/settings/SettingsSaveBar"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible"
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
import { Switch } from "@/components/ui/switch"
import { Textarea } from "@/components/ui/textarea"
import {
  ApiClientError,
  type ConfigResponse,
  type McpServerConfig,
  type McpServerStatus,
  type ProfileConfig,
  api,
} from "@/lib/api"

interface EnvRow {
  key: string
  value: string
}

interface McpRow {
  name: string
  transport: "stdio" | "streamable_http"
  command: string
  argsText: string
  url: string
  headerRows: EnvRow[]
  envRows: EnvRow[]
  enabled: boolean
}

interface McpFormValues {
  servers: McpRow[]
}

const TRANSPORT_ITEMS: Record<"stdio" | "streamable_http", string> = {
  stdio: "stdio (local process)",
  streamable_http: "Streamable HTTP (remote URL)",
}

function recordToRows(rec: Record<string, string>): EnvRow[] {
  return Object.entries(rec).map(([key, value]) => ({ key, value }))
}

function rowsToRecord(rows: EnvRow[]): Record<string, string> {
  const out: Record<string, string> = {}
  for (const { key, value } of rows) {
    const clean = key.trim()
    if (clean) out[clean] = value
  }
  return out
}

function profileToMcpForm(profile: ProfileConfig): McpFormValues {
  return {
    servers: Object.entries(profile.mcp_servers).map(([name, cfg]) => ({
      name,
      transport: cfg.transport,
      command: cfg.command ?? "",
      argsText: cfg.args.join(" "),
      url: cfg.url ?? "",
      headerRows: recordToRows(cfg.headers),
      envRows: recordToRows(cfg.env),
      enabled: cfg.enabled,
    })),
  }
}

function mcpFormToProfile(values: McpFormValues, base: ProfileConfig): ProfileConfig {
  const mcp_servers: Record<string, McpServerConfig> = {}
  for (const row of values.servers) {
    const name = row.name.trim()
    if (!name) continue
    mcp_servers[name] = {
      transport: row.transport,
      command: row.transport === "stdio" ? row.command.trim() || null : null,
      args:
        row.transport === "stdio"
          ? row.argsText
              .split(/\s+/)
              .map((s) => s.trim())
              .filter(Boolean)
          : [],
      url: row.transport === "streamable_http" ? row.url.trim() || null : null,
      headers: row.transport === "streamable_http" ? rowsToRecord(row.headerRows) : {},
      env: row.transport === "stdio" ? rowsToRecord(row.envRows) : {},
      enabled: row.enabled,
    }
  }
  return {
    ...base,
    mcp_servers,
  }
}

export function McpSettingsTab({
  data,
  profileSlug,
  isSaving,
  onSaveProfile,
  onFlash,
  onError,
}: {
  data: ConfigResponse
  profileSlug?: string
  isSaving: boolean
  onSaveProfile: (profile: ProfileConfig) => Promise<void>
  onFlash: (msg: string) => void
  onError: (msg: string) => void
}) {
  const queryClient = useQueryClient()

  const mcpStatusQuery = useQuery({
    queryKey: ["mcp-servers", profileSlug ?? "__active__"],
    queryFn: () => api.listMcpServers(profileSlug),
  })

  const reloadMutation = useMutation({
    mutationFn: () => api.reloadMcpServers(profileSlug),
    onSuccess: (statuses) => {
      queryClient.setQueryData(["mcp-servers", profileSlug ?? "__active__"], statuses)
      const connected = statuses.filter((s) => s.connected).length
      const totalTools = statuses.reduce((acc, s) => acc + s.tools.length, 0)
      onFlash(`MCP reloaded: ${connected}/${statuses.length} connected (${totalTools} tools).`)
    },
    onError: (err) => {
      onError(err instanceof ApiClientError ? err.message : "Failed to reload MCP servers")
    },
  })

  const form = useForm({
    defaultValues: profileToMcpForm(data.profile),
    onSubmit: async ({ value }) => {
      await onSaveProfile(mcpFormToProfile(value, data.profile))
      reloadMutation.mutate()
    },
  })

  const statusMap = new Map<string, McpServerStatus>(
    (mcpStatusQuery.data ?? []).map((s) => [s.name, s]),
  )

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
            <CardTitle className="text-base">MCP Servers</CardTitle>
            <CardDescription>
              Connect local <code>stdio</code> or remote <code>Streamable HTTP</code> MCP servers
              (e.g. <code>donsetch</code>, <code>bladebro</code>). Tools are exposed as{" "}
              <code>mcp__&lt;server&gt;__*</code>.
            </CardDescription>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            <Button
              type="button"
              variant="secondary"
              size="xs"
              disabled={reloadMutation.isPending}
              onClick={() => reloadMutation.mutate()}
            >
              <ArrowsClockwiseIcon
                className={`size-3.5 ${reloadMutation.isPending ? "animate-spin" : ""}`}
              />
              <span>Reload MCP</span>
            </Button>
            <form.Field name="servers" mode="array">
              {(field) => (
                <Button
                  type="button"
                  variant="outline"
                  size="xs"
                  onClick={() =>
                    field.pushValue({
                      name: "",
                      transport: "stdio",
                      command: "",
                      argsText: "",
                      url: "",
                      headerRows: [],
                      envRows: [],
                      enabled: true,
                    })
                  }
                >
                  <PlusIcon className="size-3.5" />
                  <span>Add MCP server</span>
                </Button>
              )}
            </form.Field>
          </div>
        </CardHeader>

        <CardContent>
          <form.Field name="servers" mode="array">
            {(field) =>
              field.state.value.length === 0 ? (
                <p className="text-xs text-muted-foreground">
                  No MCP servers configured yet. Click <strong>Add MCP server</strong> to connect
                  tools like <code>donsetch</code> or <code>bladebro</code>.
                </p>
              ) : (
                <div className="space-y-3">
                  {field.state.value.map((srv, idx) => {
                    const live = statusMap.get(srv.name)
                    const endpointSummary =
                      srv.transport === "streamable_http"
                        ? srv.url
                        : [srv.command, srv.argsText].filter(Boolean).join(" ")
                    return (
                      <Collapsible
                        key={idx}
                        defaultOpen={field.state.value.length <= 2 || !srv.name}
                        className="rounded-lg border border-border bg-muted/20"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5">
                          <CollapsibleTrigger className="group/mcp-trigger flex min-w-0 flex-1 cursor-pointer items-center gap-2 text-left">
                            <CaretRightIcon className="size-3.5 shrink-0 text-muted-foreground transition-transform group-aria-expanded/mcp-trigger:rotate-90" />
                            <PlugsConnectedIcon className="size-4 shrink-0 text-muted-foreground" />
                            <span className="truncate font-mono text-sm font-medium">
                              {srv.name || "Untitled MCP server"}
                            </span>
                            <Badge variant="outline" className="shrink-0 font-mono text-[10px]">
                              {srv.transport}
                            </Badge>
                            {live && (
                              <Badge
                                variant={
                                  live.connected
                                    ? "default"
                                    : live.error
                                      ? "destructive"
                                      : "secondary"
                                }
                                className="shrink-0 text-[10px]"
                              >
                                {live.connected
                                  ? `connected · ${live.tools.length} tools`
                                  : live.enabled
                                    ? live.error
                                      ? "error"
                                      : "idle"
                                    : "disabled"}
                              </Badge>
                            )}
                            {endpointSummary && (
                              <span className="hidden truncate font-mono text-xs text-muted-foreground sm:inline">
                                {endpointSummary}
                              </span>
                            )}
                          </CollapsibleTrigger>
                          <div className="flex shrink-0 items-center gap-2">
                            <form.Field name={`servers[${idx}].enabled`}>
                              {(sub) => (
                                <Switch
                                  aria-label={`Enable ${srv.name || "MCP server"}`}
                                  checked={sub.state.value}
                                  onCheckedChange={(checked) => sub.handleChange(checked)}
                                />
                              )}
                            </form.Field>
                            <Button
                              type="button"
                              variant="ghost"
                              size="icon-xs"
                              aria-label="Remove MCP server"
                              onClick={() => field.removeValue(idx)}
                            >
                              <TrashIcon className="size-3.5 text-muted-foreground hover:text-destructive" />
                            </Button>
                          </div>
                        </div>

                        {live?.error && (
                          <div className="px-3.5 pb-2.5">
                            <Alert variant="destructive">
                              <WarningCircleIcon className="size-4" />
                              <AlertDescription className="text-xs">{live.error}</AlertDescription>
                            </Alert>
                          </div>
                        )}

                        <CollapsibleContent className="space-y-3 border-t border-border/60 px-3.5 py-3">
                          {live && live.tools.length > 0 && (
                            <div className="flex flex-wrap gap-1">
                              {live.tools.map((t) => (
                                <Badge
                                  key={t.full_name}
                                  variant="secondary"
                                  className="font-mono text-[10px]"
                                  title={t.description}
                                >
                                  {t.full_name}
                                </Badge>
                              ))}
                            </div>
                          )}

                          <FieldGroup>
                            <div className="grid gap-3 sm:grid-cols-2">
                              <form.Field name={`servers[${idx}].name`}>
                                {(sub) => (
                                  <Field>
                                    <FieldLabel>Server name</FieldLabel>
                                    <Input
                                      value={sub.state.value}
                                      onChange={(e) => sub.handleChange(e.target.value)}
                                      placeholder="donsetch"
                                      className="font-mono"
                                    />
                                  </Field>
                                )}
                              </form.Field>

                              <form.Field name={`servers[${idx}].transport`}>
                                {(sub) => (
                                  <Field>
                                    <FieldLabel>Transport</FieldLabel>
                                    <Select
                                      value={sub.state.value}
                                      items={TRANSPORT_ITEMS}
                                      onValueChange={(val) =>
                                        val && sub.handleChange(val as "stdio" | "streamable_http")
                                      }
                                    >
                                      <SelectTrigger className="w-full">
                                        <SelectValue />
                                      </SelectTrigger>
                                      <SelectContent>
                                        <SelectItem value="stdio">stdio (local process)</SelectItem>
                                        <SelectItem value="streamable_http">
                                          Streamable HTTP (remote URL)
                                        </SelectItem>
                                      </SelectContent>
                                    </Select>
                                  </Field>
                                )}
                              </form.Field>
                            </div>

                            <form.Subscribe selector={(s) => s.values.servers[idx]?.transport}>
                              {(transport) =>
                                transport === "streamable_http" ? (
                                  <div className="space-y-3">
                                    <form.Field name={`servers[${idx}].url`}>
                                      {(sub) => (
                                        <Field>
                                          <FieldLabel>Endpoint URL</FieldLabel>
                                          <Input
                                            value={sub.state.value}
                                            onChange={(e) => sub.handleChange(e.target.value)}
                                            placeholder="https://mcp.example.com/mcp"
                                            className="font-mono"
                                          />
                                        </Field>
                                      )}
                                    </form.Field>
                                    <form.Field name={`servers[${idx}].headerRows`} mode="array">
                                      {(list) => (
                                        <Field>
                                          <div className="flex items-center justify-between">
                                            <FieldLabel className="inline-flex items-center gap-1.5">
                                              <span>Headers (optional)</span>
                                              <FieldHint>
                                                Sent with every request. Supports{" "}
                                                <code>{"${ENV_VAR}"}</code>.
                                              </FieldHint>
                                            </FieldLabel>
                                            <Button
                                              type="button"
                                              variant="outline"
                                              size="xs"
                                              onClick={() => list.pushValue({ key: "", value: "" })}
                                            >
                                              <PlusIcon className="size-3.5" />
                                              <span>Add header</span>
                                            </Button>
                                          </div>
                                          {list.state.value.length === 0 ? (
                                            <p className="text-xs text-muted-foreground">
                                              No custom headers.
                                            </p>
                                          ) : (
                                            <div className="space-y-2">
                                              {list.state.value.map((_, hIdx) => (
                                                <div key={hIdx} className="flex items-start gap-2">
                                                  <form.Field
                                                    name={`servers[${idx}].headerRows[${hIdx}].key`}
                                                  >
                                                    {(sub) => (
                                                      <Input
                                                        value={sub.state.value}
                                                        onChange={(e) =>
                                                          sub.handleChange(e.target.value)
                                                        }
                                                        placeholder="KEY"
                                                        className="font-mono"
                                                      />
                                                    )}
                                                  </form.Field>
                                                  <form.Field
                                                    name={`servers[${idx}].headerRows[${hIdx}].value`}
                                                  >
                                                    {(sub) => (
                                                      <Textarea
                                                        value={sub.state.value}
                                                        onChange={(e) =>
                                                          sub.handleChange(e.target.value)
                                                        }
                                                        rows={1}
                                                        placeholder="value or ${ENV_VAR}"
                                                        className="min-h-8 font-mono text-base md:text-xs"
                                                      />
                                                    )}
                                                  </form.Field>
                                                  <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="icon-sm"
                                                    aria-label="Remove header"
                                                    onClick={() => list.removeValue(hIdx)}
                                                  >
                                                    <TrashIcon className="size-4 text-muted-foreground hover:text-destructive" />
                                                  </Button>
                                                </div>
                                              ))}
                                            </div>
                                          )}
                                        </Field>
                                      )}
                                    </form.Field>
                                  </div>
                                ) : (
                                  <div className="space-y-3">
                                    <div className="grid gap-3 sm:grid-cols-2">
                                      <form.Field name={`servers[${idx}].command`}>
                                        {(sub) => (
                                          <Field>
                                            <FieldLabel>Command</FieldLabel>
                                            <Input
                                              value={sub.state.value}
                                              onChange={(e) => sub.handleChange(e.target.value)}
                                              placeholder="donsetch-mcp"
                                              className="font-mono"
                                            />
                                          </Field>
                                        )}
                                      </form.Field>
                                      <form.Field name={`servers[${idx}].argsText`}>
                                        {(sub) => (
                                          <Field>
                                            <FieldLabel className="inline-flex items-center gap-1.5">
                                              <span>Arguments</span>
                                              <FieldHint>Space-separated CLI arguments.</FieldHint>
                                            </FieldLabel>
                                            <Input
                                              value={sub.state.value}
                                              onChange={(e) => sub.handleChange(e.target.value)}
                                              placeholder="--stdio"
                                              className="font-mono"
                                            />
                                          </Field>
                                        )}
                                      </form.Field>
                                    </div>
                                    <form.Field name={`servers[${idx}].envRows`} mode="array">
                                      {(list) => (
                                        <Field>
                                          <div className="flex items-center justify-between">
                                            <FieldLabel className="inline-flex items-center gap-1.5">
                                              <span>Env vars (optional)</span>
                                              <FieldHint>
                                                Passed to the server process. Supports{" "}
                                                <code>{"${ENV_VAR}"}</code>.
                                              </FieldHint>
                                            </FieldLabel>
                                            <Button
                                              type="button"
                                              variant="outline"
                                              size="xs"
                                              onClick={() => list.pushValue({ key: "", value: "" })}
                                            >
                                              <PlusIcon className="size-3.5" />
                                              <span>Add var</span>
                                            </Button>
                                          </div>
                                          {list.state.value.length === 0 ? (
                                            <p className="text-xs text-muted-foreground">
                                              No custom environment variables.
                                            </p>
                                          ) : (
                                            <div className="space-y-2">
                                              {list.state.value.map((_, eIdx) => (
                                                <div key={eIdx} className="flex items-start gap-2">
                                                  <form.Field
                                                    name={`servers[${idx}].envRows[${eIdx}].key`}
                                                  >
                                                    {(sub) => (
                                                      <Input
                                                        value={sub.state.value}
                                                        onChange={(e) =>
                                                          sub.handleChange(e.target.value)
                                                        }
                                                        placeholder="KEY"
                                                        className="font-mono"
                                                      />
                                                    )}
                                                  </form.Field>
                                                  <form.Field
                                                    name={`servers[${idx}].envRows[${eIdx}].value`}
                                                  >
                                                    {(sub) => (
                                                      <Textarea
                                                        value={sub.state.value}
                                                        onChange={(e) =>
                                                          sub.handleChange(e.target.value)
                                                        }
                                                        rows={1}
                                                        placeholder="value or ${ENV_VAR}"
                                                        className="min-h-8 font-mono text-base md:text-xs"
                                                      />
                                                    )}
                                                  </form.Field>
                                                  <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="icon-sm"
                                                    aria-label="Remove variable"
                                                    onClick={() => list.removeValue(eIdx)}
                                                  >
                                                    <TrashIcon className="size-4 text-muted-foreground hover:text-destructive" />
                                                  </Button>
                                                </div>
                                              ))}
                                            </div>
                                          )}
                                        </Field>
                                      )}
                                    </form.Field>
                                  </div>
                                )
                              }
                            </form.Subscribe>
                          </FieldGroup>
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
            isSaving={isSaving || reloadMutation.isPending}
            onReset={() => form.reset()}
            label="Save & reload MCP servers"
          />
        )}
      </form.Subscribe>
    </form>
  )
}
