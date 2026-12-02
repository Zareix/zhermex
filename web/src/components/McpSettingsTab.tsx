import {
  ArrowsClockwiseIcon,
  FloppyDiskIcon,
  PlugsConnectedIcon,
  PlusIcon,
  TrashIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react";
import { useForm } from "@tanstack/react-form";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Field, FieldGroup, FieldLabel } from "@/components/ui/field";
import { FieldHint } from "@/components/ui/field-hint";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import {
  ApiClientError,
  type ConfigResponse,
  type McpServerConfig,
  type McpServerStatus,
  type ProfileConfig,
  api,
} from "@/lib/api";

interface McpRow {
  name: string;
  transport: "stdio" | "streamable_http";
  command: string;
  argsText: string;
  url: string;
  headersText: string;
  envText: string;
  enabled: boolean;
}

interface McpFormValues {
  servers: McpRow[];
}

const TRANSPORT_ITEMS: Record<"stdio" | "streamable_http", string> = {
  stdio: "stdio (local process)",
  streamable_http: "Streamable HTTP (remote URL)",
};

function recordToLines(rec: Record<string, string>): string {
  return Object.entries(rec)
    .map(([k, v]) => `${k}=${v}`)
    .join("\n");
}

function linesToRecord(raw: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const line of raw.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const eq = trimmed.indexOf("=");
    if (eq > 0) {
      const k = trimmed.slice(0, eq).trim();
      const v = trimmed.slice(eq + 1).trim();
      if (k) out[k] = v;
    }
  }
  return out;
}

function profileToMcpForm(profile: ProfileConfig): McpFormValues {
  return {
    servers: Object.entries(profile.mcp_servers).map(([name, cfg]) => ({
      name,
      transport: cfg.transport,
      command: cfg.command ?? "",
      argsText: (cfg.args ?? []).join(" "),
      url: cfg.url ?? "",
      headersText: recordToLines(cfg.headers ?? {}),
      envText: recordToLines(cfg.env ?? {}),
      enabled: cfg.enabled,
    })),
  };
}

function mcpFormToProfile(values: McpFormValues, base: ProfileConfig): ProfileConfig {
  const mcp_servers: Record<string, McpServerConfig> = {};
  for (const row of values.servers) {
    const name = row.name.trim();
    if (!name) continue;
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
      headers: row.transport === "streamable_http" ? linesToRecord(row.headersText) : {},
      env: row.transport === "stdio" ? linesToRecord(row.envText) : {},
      enabled: row.enabled,
    };
  }
  return {
    ...base,
    mcp_servers,
  };
}

export function McpSettingsTab({
  data,
  isSaving,
  onSaveProfile,
  onFlash,
  onError,
}: {
  data: ConfigResponse;
  isSaving: boolean;
  onSaveProfile: (profile: ProfileConfig) => Promise<void>;
  onFlash: (msg: string) => void;
  onError: (msg: string) => void;
}) {
  const queryClient = useQueryClient();

  const mcpStatusQuery = useQuery({
    queryKey: ["mcp-servers"],
    queryFn: api.listMcpServers,
  });

  const reloadMutation = useMutation({
    mutationFn: api.reloadMcpServers,
    onSuccess: (statuses) => {
      queryClient.setQueryData(["mcp-servers"], statuses);
      const connected = statuses.filter((s) => s.connected).length;
      const totalTools = statuses.reduce((acc, s) => acc + s.tools.length, 0);
      onFlash(`MCP reloaded: ${connected}/${statuses.length} connected (${totalTools} tools).`);
    },
    onError: (err) => {
      onError(err instanceof ApiClientError ? err.message : "Failed to reload MCP servers");
    },
  });

  const form = useForm({
    defaultValues: profileToMcpForm(data.profile),
    onSubmit: async ({ value }) => {
      await onSaveProfile(mcpFormToProfile(value, data.profile));
      reloadMutation.mutate();
    },
  });

  const statusMap = new Map<string, McpServerStatus>(
    (mcpStatusQuery.data ?? []).map((s) => [s.name, s]),
  );

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        e.stopPropagation();
        void form.handleSubmit();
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
                      headersText: "",
                      envText: "",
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
                <div className="space-y-4">
                  {field.state.value.map((srv, idx) => {
                    const live = statusMap.get(srv.name);
                    return (
                      <div
                        key={idx}
                        className="space-y-3 rounded-lg border border-border bg-muted/20 p-3.5"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <div className="flex flex-wrap items-center gap-1.5">
                            <PlugsConnectedIcon className="size-4 text-muted-foreground" />
                            <Badge variant="outline" className="font-mono text-[10px]">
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
                                className="text-[10px]"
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
                          </div>
                          <div className="flex items-center gap-2">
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
                          <Alert variant="destructive">
                            <WarningCircleIcon className="size-4" />
                            <AlertDescription className="text-xs">{live.error}</AlertDescription>
                          </Alert>
                        )}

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
                                      val &&
                                      sub.handleChange(val as "stdio" | "streamable_http")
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
                                   <form.Field name={`servers[${idx}].headersText`}>
                                    {(sub) => (
                                      <Field>
                                        <FieldLabel className="inline-flex items-center gap-1.5">
                                          <span>Headers (optional)</span>
                                          <FieldHint>
                                            One <code>Key=Value</code> per line. Supports{" "}
                                            <code>{"${ENV_VAR}"}</code>.
                                          </FieldHint>
                                        </FieldLabel>
                                        <Input
                                          value={sub.state.value}
                                          onChange={(e) => sub.handleChange(e.target.value)}
                                          placeholder="Authorization=Bearer ${MCP_TOKEN}"
                                          className="font-mono"
                                        />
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
                                  <form.Field name={`servers[${idx}].envText`}>
                                    {(sub) => (
                                      <Field>
                                        <FieldLabel className="inline-flex items-center gap-1.5">
                                          <span>Env vars (optional)</span>
                                          <FieldHint>
                                            One <code>KEY=VALUE</code> per line. Supports{" "}
                                            <code>{"${ENV_VAR}"}</code>.
                                          </FieldHint>
                                        </FieldLabel>
                                        <Input
                                          value={sub.state.value}
                                          onChange={(e) => sub.handleChange(e.target.value)}
                                          placeholder="API_KEY=${DONSETCH_API_KEY}"
                                          className="font-mono"
                                        />
                                      </Field>
                                    )}
                                  </form.Field>
                                </div>
                              )
                            }
                          </form.Subscribe>
                        </FieldGroup>
                      </div>
                    );
                  })}
                </div>
              )
            }
          </form.Field>
        </CardContent>
      </Card>

      <div className="flex justify-end">
        <Button type="submit" disabled={isSaving || reloadMutation.isPending}>
          <FloppyDiskIcon className="size-4" />
          <span>{isSaving ? "Saving..." : "Save & reload MCP servers"}</span>
        </Button>
      </div>
    </form>
  );
}
