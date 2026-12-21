import {
  ArrowClockwiseIcon,
  ChartBarIcon,
  ChatCircleTextIcon,
  ClockIcon,
  CpuIcon,
  DatabaseIcon,
  LightningIcon,
  PlugsConnectedIcon,
  PulseIcon,
  WarningCircleIcon,
  WrenchIcon,
} from "@phosphor-icons/react"
import { useQuery } from "@tanstack/react-query"
import { useState } from "react"

import { Alert, AlertDescription } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Progress } from "@/components/ui/progress"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Separator } from "@/components/ui/separator"
import { Skeleton } from "@/components/ui/skeleton"
import { ApiClientError, type DailyUsagePoint, api } from "@/lib/api"

type RangeOption = "7" | "30" | "90" | "0"

const RANGE_LABELS: Record<RangeOption, string> = {
  "7": "Last 7 days",
  "30": "Last 30 days",
  "90": "Last 90 days",
  "0": "All time",
}

function formatNumber(n: number): string {
  return new Intl.NumberFormat().format(n)
}

function formatCompactTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`
  if (n >= 10_000) return `${(n / 1_000).toFixed(1)}k`
  return formatNumber(n)
}

function formatMs(ms: number | null | undefined): string {
  if (ms == null) return "—"
  if (ms >= 60_000) return `${(ms / 60_000).toFixed(1)}m`
  if (ms >= 1_000) return `${(ms / 1_000).toFixed(2)}s`
  return `${Math.round(ms)}ms`
}

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${bytes} B`
}

function formatUptime(secs: number): string {
  const days = Math.floor(secs / 86_400)
  const hours = Math.floor((secs % 86_400) / 3_600)
  const mins = Math.floor((secs % 3_600) / 60)
  if (days > 0) return `${days}d ${hours}h`
  if (hours > 0) return `${hours}h ${mins}m`
  if (mins > 0) return `${mins}m ${secs % 60}s`
  return `${secs}s`
}

function formatUsd(cost: number | null | undefined): string {
  if (cost == null) return "—"
  if (cost === 0) return "$0.00"
  if (cost < 0.01) return `$${cost.toFixed(4)}`
  return `$${cost.toFixed(2)}`
}

function formatPct(ratio: number): string {
  return `${(ratio * 100).toFixed(ratio > 0 && ratio < 0.01 ? 2 : 1)}%`
}

function formatShortDateTime(iso: string): string {
  const dt = new Date(iso)
  if (Number.isNaN(dt.getTime())) return iso
  return dt.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  })
}

function DailyUsageChart({ points }: { points: DailyUsagePoint[] }) {
  const [selected, setSelected] = useState<DailyUsagePoint | null>(null)

  if (points.length === 0) {
    return (
      <div className="flex h-36 items-center justify-center rounded-lg border border-dashed border-border text-xs text-muted-foreground">
        No runs recorded in this window yet.
      </div>
    )
  }

  const maxTokens = Math.max(...points.map((p) => p.total_tokens), 1)
  const maxRuns = Math.max(...points.map((p) => p.runs), 1)
  const useTokens = points.some((p) => p.total_tokens > 0)
  const active = selected ?? points[points.length - 1]

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-muted/40 px-3 py-2 text-xs">
        <div className="flex items-center gap-2 font-medium">
          <span className="font-mono">{active.date}</span>
          <Badge variant="outline" className="text-[10px]">
            {active.runs} {active.runs === 1 ? "run" : "runs"}
          </Badge>
          {active.cron_runs > 0 && (
            <Badge variant="secondary" className="text-[10px]">
              {active.chat_runs} chat · {active.cron_runs} cron
            </Badge>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-3 font-mono text-[11px] text-muted-foreground">
          <span>In: {formatCompactTokens(active.prompt_tokens)}</span>
          {(active.cache_read_tokens ?? 0) > 0 && (
            <span>Cached: {formatCompactTokens(active.cache_read_tokens ?? 0)}</span>
          )}
          <span>Out: {formatCompactTokens(active.completion_tokens)}</span>
          <span className="font-semibold text-foreground">
            Total: {formatCompactTokens(active.total_tokens)}
          </span>
          {active.estimated_cost_usd != null && (
            <span className="text-foreground">{formatUsd(active.estimated_cost_usd)}</span>
          )}
        </div>
      </div>

      <div className="flex h-36 items-end gap-1.5 overflow-x-auto pb-1">
        {points.map((pt) => {
          const val = useTokens ? pt.total_tokens : pt.runs
          const max = useTokens ? maxTokens : maxRuns
          const heightPct = Math.max(Math.round((val / max) * 100), val > 0 ? 6 : 2)
          const promptShare =
            pt.total_tokens > 0 ? Math.round((pt.prompt_tokens / pt.total_tokens) * 100) : 100
          const isSelected = active.date === pt.date

          return (
            <button
              key={pt.date}
              type="button"
              onMouseEnter={() => setSelected(pt)}
              onFocus={() => setSelected(pt)}
              onClick={() => setSelected(pt)}
              title={`${pt.date}: ${formatNumber(pt.total_tokens)} tokens (${pt.runs} runs)`}
              className="group flex h-full min-w-6 flex-1 cursor-pointer flex-col items-center justify-end gap-1 focus:outline-none"
            >
              <div className="flex h-28 w-full max-w-9 items-end justify-center">
                <div
                  className={`flex w-full flex-col justify-end overflow-hidden rounded-t-sm transition-all ${
                    isSelected
                      ? "ring-2 ring-ring ring-offset-1 ring-offset-background"
                      : "opacity-85 group-hover:opacity-100"
                  }`}
                  style={{ height: `${heightPct}%` }}
                >
                  {useTokens && pt.completion_tokens > 0 && (
                    <div
                      className="w-full bg-chart-2"
                      style={{ height: `${100 - promptShare}%` }}
                    />
                  )}
                  <div
                    className="w-full bg-chart-1"
                    style={{ height: `${useTokens ? promptShare : 100}%` }}
                  />
                </div>
              </div>
              <span className="font-mono text-[10px] text-muted-foreground">
                {pt.date.slice(5)}
              </span>
            </button>
          )
        })}
      </div>

      <div className="flex items-center gap-4 text-[11px] text-muted-foreground">
        <span className="inline-flex items-center gap-1.5">
          <span className="inline-block size-2.5 rounded-xs bg-chart-1" />
          <span>{useTokens ? "Prompt tokens" : "Runs"}</span>
        </span>
        {useTokens && (
          <span className="inline-flex items-center gap-1.5">
            <span className="inline-block size-2.5 rounded-xs bg-chart-2" />
            <span>Completion tokens</span>
          </span>
        )}
      </div>
    </div>
  )
}

export function ObservabilityTab() {
  const [range, setRange] = useState<RangeOption>("30")

  const statsQuery = useQuery({
    queryKey: ["usage-stats", range],
    queryFn: () => api.usageStats({ days: Number(range) }),
    refetchInterval: 30_000,
  })

  const healthQuery = useQuery({
    queryKey: ["health-details"],
    queryFn: api.healthDetails,
    refetchInterval: 15_000,
  })

  const isRefreshing = statsQuery.isFetching || healthQuery.isFetching
  const refreshAll = () => {
    void statsQuery.refetch()
    void healthQuery.refetch()
  }

  const errorMessage =
    statsQuery.error instanceof ApiClientError
      ? statsQuery.error.message
      : healthQuery.error instanceof ApiClientError
        ? healthQuery.error.message
        : statsQuery.error || healthQuery.error
          ? "Failed to load observability data."
          : null

  const stats = statsQuery.data
  const health = healthQuery.data

  const chatTokens = stats?.by_source.chat.total_tokens ?? 0
  const cronTokens = stats?.by_source.cron.total_tokens ?? 0
  const sourceTotalTokens = chatTokens + cronTokens
  const chatSharePct =
    sourceTotalTokens > 0
      ? Math.round((chatTokens / sourceTotalTokens) * 100)
      : (stats?.by_source.chat.runs ?? 0) + (stats?.by_source.cron.runs ?? 0) > 0
        ? Math.round(
            ((stats?.by_source.chat.runs ?? 0) /
              ((stats?.by_source.chat.runs ?? 0) + (stats?.by_source.cron.runs ?? 0))) *
              100,
          )
        : 0

  return (
    <div className="space-y-4">
      {/* Controls bar */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2 text-xs text-muted-foreground">
          <PulseIcon className="size-4 text-primary" />
          <span>Built-in profile usage analytics & live system health</span>
        </div>
        <div className="flex items-center gap-2">
          <Select
            value={range}
            items={RANGE_LABELS}
            onValueChange={(val) => {
              if (val === "7" || val === "30" || val === "90" || val === "0") {
                setRange(val)
              }
            }}
          >
            <SelectTrigger className="w-36" size="sm" aria-label="Time window">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="7">Last 7 days</SelectItem>
              <SelectItem value="30">Last 30 days</SelectItem>
              <SelectItem value="90">Last 90 days</SelectItem>
              <SelectItem value="0">All time</SelectItem>
            </SelectContent>
          </Select>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={isRefreshing}
            onClick={refreshAll}
          >
            <ArrowClockwiseIcon className={`size-3.5 ${isRefreshing ? "animate-spin" : ""}`} />
            <span>Refresh</span>
          </Button>
        </div>
      </div>

      {errorMessage && (
        <Alert variant="destructive">
          <WarningCircleIcon className="size-4" />
          <AlertDescription>{errorMessage}</AlertDescription>
        </Alert>
      )}

      {/* KPI Cards */}
      {statsQuery.isLoading || !stats ? (
        <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
          <Skeleton className="h-24 rounded-xl" />
          <Skeleton className="h-24 rounded-xl" />
          <Skeleton className="h-24 rounded-xl" />
          <Skeleton className="h-24 rounded-xl" />
        </div>
      ) : (
        <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
          <Card>
            <CardContent className="pt-4">
              <div className="flex items-center justify-between text-xs text-muted-foreground">
                <span>Total tokens</span>
                <ChartBarIcon className="size-3.5" />
              </div>
              <p className="mt-1.5 font-mono text-xl font-semibold tracking-tight">
                {formatCompactTokens(stats.totals.total_tokens)}
              </p>
              <p className="mt-0.5 truncate font-mono text-[11px] text-muted-foreground">
                {formatCompactTokens(stats.totals.prompt_tokens)} in ·{" "}
                {formatCompactTokens(stats.totals.completion_tokens)} out
              </p>
              {(stats.totals.cache_read_tokens ?? 0) > 0 ||
              (stats.totals.cache_creation_input_tokens ?? 0) > 0 ? (
                <p className="mt-0.5 truncate font-mono text-[11px] text-muted-foreground">
                  Cache: {formatCompactTokens(stats.totals.cache_read_tokens ?? 0)} read ·{" "}
                  {formatCompactTokens(stats.totals.cache_creation_input_tokens ?? 0)} created
                  {stats.totals.cache_hit_rate != null
                    ? ` · ${formatPct(stats.totals.cache_hit_rate)} hit`
                    : ""}
                </p>
              ) : null}
            </CardContent>
          </Card>

          <Card>
            <CardContent className="pt-4">
              <div className="flex items-center justify-between text-xs text-muted-foreground">
                <span>Agent runs</span>
                <CpuIcon className="size-3.5" />
              </div>
              <p className="mt-1.5 font-mono text-xl font-semibold tracking-tight">
                {formatNumber(stats.totals.runs_total)}
              </p>
              <p className="mt-0.5 truncate text-[11px] text-muted-foreground">
                {stats.totals.turns_total} turns · {stats.totals.runs_failed} failed
              </p>
            </CardContent>
          </Card>

          <Card>
            <CardContent className="pt-4">
              <div className="flex items-center justify-between text-xs text-muted-foreground">
                <span>Avg TTFT</span>
                <LightningIcon className="size-3.5" />
              </div>
              <p className="mt-1.5 font-mono text-xl font-semibold tracking-tight">
                {formatMs(stats.totals.avg_ttft_ms)}
              </p>
              <p className="mt-0.5 truncate font-mono text-[11px] text-muted-foreground">
                Avg run: {formatMs(stats.totals.avg_duration_ms)}
              </p>
            </CardContent>
          </Card>

          <Card>
            <CardContent className="pt-4">
              <div className="flex items-center justify-between text-xs text-muted-foreground">
                <span>{stats.totals.estimated_cost_usd != null ? "Est. cost" : "Active runs"}</span>
                <PulseIcon className="size-3.5" />
              </div>
              <p className="mt-1.5 font-mono text-xl font-semibold tracking-tight">
                {stats.totals.estimated_cost_usd != null
                  ? formatUsd(stats.totals.estimated_cost_usd)
                  : (health?.active_runs.total_count ?? 0)}
              </p>
              <p className="mt-0.5 truncate text-[11px] text-muted-foreground">
                {stats.totals.estimated_cost_usd != null
                  ? "From model_pricing"
                  : health
                    ? `Uptime ${formatUptime(health.uptime_secs)}`
                    : "Configure model_pricing"}
              </p>
            </CardContent>
          </Card>
        </div>
      )}

      {/* Daily Usage Chart */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Daily Usage</CardTitle>
          <CardDescription>
            Token consumption and run volume across {RANGE_LABELS[range].toLowerCase()}.
          </CardDescription>
        </CardHeader>
        <CardContent>
          {statsQuery.isLoading || !stats ? (
            <Skeleton className="h-44 w-full rounded-lg" />
          ) : (
            <DailyUsageChart points={stats.daily} />
          )}
        </CardContent>
      </Card>

      {/* Chat vs Cron & Models */}
      {stats && (
        <div className="grid gap-4 lg:grid-cols-2">
          <Card>
            <CardHeader>
              <CardTitle className="text-base">Chat vs. Crons</CardTitle>
              <CardDescription>
                Interactive conversations compared to autonomous scheduled prompts.
              </CardDescription>
            </CardHeader>
            <CardContent className="space-y-4">
              <div className="space-y-1.5">
                <div className="flex items-center justify-between text-xs">
                  <span className="inline-flex items-center gap-1.5 font-medium">
                    <ChatCircleTextIcon className="size-3.5 text-primary" />
                    <span>Chat</span>
                  </span>
                  <span className="font-mono text-muted-foreground">
                    {formatCompactTokens(stats.by_source.chat.total_tokens)} tokens ·{" "}
                    {stats.by_source.chat.runs} runs
                  </span>
                </div>
                <Progress value={chatSharePct} />
                <div className="flex items-center justify-between text-xs">
                  <span className="inline-flex items-center gap-1.5 font-medium">
                    <ClockIcon className="size-3.5 text-muted-foreground" />
                    <span>Crons</span>
                  </span>
                  <span className="font-mono text-muted-foreground">
                    {formatCompactTokens(stats.by_source.cron.total_tokens)} tokens ·{" "}
                    {stats.by_source.cron.runs} runs
                  </span>
                </div>
              </div>

              {(stats.by_source.chat.estimated_cost_usd != null ||
                stats.by_source.cron.estimated_cost_usd != null) && (
                <>
                  <Separator />
                  <div className="flex items-center justify-between text-xs text-muted-foreground">
                    <span>Estimated cost split</span>
                    <span className="font-mono text-foreground">
                      Chat {formatUsd(stats.by_source.chat.estimated_cost_usd)} · Cron{" "}
                      {formatUsd(stats.by_source.cron.estimated_cost_usd)}
                    </span>
                  </div>
                </>
              )}
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle className="text-base">Models</CardTitle>
              <CardDescription>Token consumption and latency by model.</CardDescription>
            </CardHeader>
            <CardContent>
              {stats.by_model.length === 0 ? (
                <p className="text-xs text-muted-foreground">No model usage recorded yet.</p>
              ) : (
                <div className="space-y-2.5">
                  {stats.by_model.map((m) => (
                    <div
                      key={m.model}
                      className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border px-3 py-2 text-xs"
                    >
                      <div className="min-w-0 flex-1">
                        <p className="truncate font-mono font-medium">{m.model}</p>
                        <p className="mt-0.5 font-mono text-[11px] text-muted-foreground">
                          {m.runs} runs · TTFT {formatMs(m.avg_ttft_ms)} · Avg{" "}
                          {formatMs(m.avg_duration_ms)}
                          {(m.cache_read_tokens ?? 0) > 0
                            ? ` · Cache ${formatCompactTokens(m.cache_read_tokens ?? 0)}${
                                m.cache_hit_rate != null ? ` (${formatPct(m.cache_hit_rate)})` : ""
                              }`
                            : ""}
                        </p>
                      </div>
                      <div className="text-right font-mono">
                        <p className="font-semibold">{formatCompactTokens(m.total_tokens)}</p>
                        {m.estimated_cost_usd != null && (
                          <p className="text-[11px] text-muted-foreground">
                            {formatUsd(m.estimated_cost_usd)}
                          </p>
                        )}
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </CardContent>
          </Card>
        </div>
      )}

      {/* Tools & MCP Reliability */}
      {stats && (
        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-2 text-base">
              <WrenchIcon className="size-4" />
              <span>Tools & MCP Reliability</span>
            </CardTitle>
            <CardDescription>
              Call volume, error rates, and execution latency for built-in and MCP tools.
            </CardDescription>
          </CardHeader>
          <CardContent className="space-y-3">
            {stats.mcp_servers.length > 0 && (
              <div className="flex flex-wrap gap-2">
                {stats.mcp_servers.map((srv) => (
                  <div
                    key={srv.server}
                    className="inline-flex items-center gap-2 rounded-md border border-border bg-muted/30 px-2.5 py-1 text-xs"
                  >
                    <PlugsConnectedIcon className="size-3.5 text-primary" />
                    <span className="font-mono font-medium">{srv.server}</span>
                    <span className="font-mono text-muted-foreground">
                      {srv.calls} calls · {formatMs(srv.avg_duration_ms)}
                    </span>
                    {srv.errors > 0 && (
                      <Badge variant="destructive" className="text-[10px]">
                        {formatPct(srv.error_rate)} err
                      </Badge>
                    )}
                  </div>
                ))}
              </div>
            )}

            {stats.tools.length === 0 ? (
              <p className="text-xs text-muted-foreground">
                No tool executions recorded in this window.
              </p>
            ) : (
              <div className="overflow-x-auto">
                <table className="w-full text-left text-xs">
                  <thead>
                    <tr className="border-b border-border text-[11px] text-muted-foreground">
                      <th className="py-2 pr-3 font-medium">Tool</th>
                      <th className="px-2 py-2 text-right font-medium">Calls</th>
                      <th className="px-2 py-2 text-right font-medium">Errors</th>
                      <th className="px-2 py-2 text-right font-medium">Avg latency</th>
                      <th className="py-2 pl-2 text-right font-medium">Max</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border/60">
                    {stats.tools.map((tool) => (
                      <tr key={`${tool.tool_name}-${tool.mcp_server ?? ""}`}>
                        <td className="py-2 pr-3">
                          <div className="flex items-center gap-1.5">
                            <span className="font-mono font-medium">{tool.tool_name}</span>
                            {tool.mcp_server && (
                              <Badge variant="outline" className="font-mono text-[10px]">
                                mcp:{tool.mcp_server}
                              </Badge>
                            )}
                          </div>
                        </td>
                        <td className="px-2 py-2 text-right font-mono">
                          {formatNumber(tool.calls)}
                        </td>
                        <td className="px-2 py-2 text-right font-mono">
                          {tool.errors > 0 ? (
                            <Badge variant="destructive" className="font-mono text-[10px]">
                              {tool.errors} ({formatPct(tool.error_rate)})
                            </Badge>
                          ) : (
                            <span className="text-muted-foreground">0</span>
                          )}
                        </td>
                        <td className="px-2 py-2 text-right font-mono">
                          {formatMs(tool.avg_duration_ms)}
                        </td>
                        <td className="py-2 pl-2 text-right font-mono text-muted-foreground">
                          {formatMs(tool.max_duration_ms)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </CardContent>
        </Card>
      )}

      {/* System Health Details */}
      <Card>
        <CardHeader>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <CardTitle className="flex items-center gap-2 text-base">
                <DatabaseIcon className="size-4" />
                <span>System Health</span>
              </CardTitle>
              <CardDescription>
                Live runtime status, SQLite storage footprint, MCP connectivity, and upcoming crons.
              </CardDescription>
            </div>
            {health && (
              <div className="flex flex-wrap items-center gap-1.5">
                <Badge variant="secondary" className="font-mono text-[10px]">
                  v{health.version}
                </Badge>
                <Badge variant="outline" className="font-mono text-[10px]">
                  logs:{health.observability.log_format}
                </Badge>
                <Badge
                  variant={health.observability.otlp_enabled ? "default" : "outline"}
                  className="font-mono text-[10px]"
                >
                  {health.observability.otlp_enabled
                    ? `OTLP:${health.observability.otlp_protocol}`
                    : "OTLP:off"}
                </Badge>
              </div>
            )}
          </div>
        </CardHeader>
        <CardContent>
          {healthQuery.isLoading || !health ? (
            <Skeleton className="h-40 w-full rounded-lg" />
          ) : (
            <div className="space-y-4">
              <div className="grid gap-3 sm:grid-cols-3">
                <div className="rounded-lg border border-border bg-muted/20 p-3 text-xs">
                  <p className="text-muted-foreground">Runtime & Active Runs</p>
                  <p className="mt-1 font-mono text-sm font-semibold">
                    {health.active_runs.profile_count} profile / {health.active_runs.total_count}{" "}
                    total
                  </p>
                  <p className="mt-0.5 text-[11px] text-muted-foreground">
                    Uptime: {formatUptime(health.uptime_secs)}
                  </p>
                </div>

                <div className="rounded-lg border border-border bg-muted/20 p-3 text-xs">
                  <p className="text-muted-foreground">SQLite Storage</p>
                  <p className="mt-1 font-mono text-sm font-semibold">
                    {formatBytes(health.storage.profile_db_bytes)} state.db
                  </p>
                  <p className="mt-0.5 text-[11px] text-muted-foreground">
                    {formatBytes(health.storage.global_db_bytes)} global.db ·{" "}
                    {formatNumber(health.storage.profile_sessions_count)} sessions ·{" "}
                    {formatNumber(health.storage.profile_messages_count)} msgs
                    {health.storage.run_events_count != null
                      ? ` · ${formatNumber(health.storage.run_events_count)} events`
                      : ""}
                  </p>
                  {health.storage.free_bytes != null && health.storage.freelist_pages != null && (
                    <p className="mt-0.5 text-[11px] text-muted-foreground">
                      Reclaimable: {formatBytes(health.storage.free_bytes)} (
                      {formatNumber(health.storage.freelist_pages)} free pages)
                    </p>
                  )}
                </div>

                <div className="rounded-lg border border-border bg-muted/20 p-3 text-xs">
                  <p className="text-muted-foreground">MCP & Crons</p>
                  <p className="mt-1 font-mono text-sm font-semibold">
                    {health.mcp.connected}/{health.mcp.enabled} MCP connected
                  </p>
                  <p className="mt-0.5 text-[11px] text-muted-foreground">
                    {health.crons.enabled}/{health.crons.total} crons enabled ·{" "}
                    {health.crons.running} running
                  </p>
                </div>
              </div>

              {health.mcp.servers.length > 0 && (
                <div className="space-y-1.5">
                  <p className="text-xs font-medium text-muted-foreground">MCP Servers</p>
                  <div className="flex flex-wrap gap-2">
                    {health.mcp.servers.map((srv) => (
                      <div
                        key={srv.name}
                        className="inline-flex items-center gap-2 rounded-md border border-border px-2.5 py-1 text-xs"
                      >
                        <span
                          className={`size-2 rounded-full ${
                            !srv.enabled
                              ? "bg-muted-foreground/40"
                              : srv.connected
                                ? "bg-emerald-500"
                                : srv.error
                                  ? "bg-destructive"
                                  : "bg-amber-500"
                          }`}
                        />
                        <span className="font-mono font-medium">{srv.name}</span>
                        <span className="text-[11px] text-muted-foreground">
                          {!srv.enabled
                            ? "disabled"
                            : srv.connected
                              ? `${srv.tools_count} tools`
                              : srv.error
                                ? "error"
                                : "idle"}
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {health.crons.next_scheduled.length > 0 && (
                <div className="space-y-1.5">
                  <p className="text-xs font-medium text-muted-foreground">Next Scheduled Crons</p>
                  <div className="space-y-1.5">
                    {health.crons.next_scheduled.map((cron) => (
                      <div
                        key={cron.id}
                        className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border px-3 py-1.5 text-xs"
                      >
                        <div className="flex min-w-0 items-center gap-2">
                          <ClockIcon className="size-3.5 shrink-0 text-muted-foreground" />
                          <span className="truncate font-medium">{cron.name}</span>
                          <Badge variant="outline" className="font-mono text-[10px]">
                            {cron.kind}
                          </Badge>
                        </div>
                        <div className="flex items-center gap-2 font-mono text-[11px] text-muted-foreground">
                          <span>{formatShortDateTime(cron.next_run_at)}</span>
                          {cron.last_status && (
                            <Badge
                              variant={cron.last_status === "failed" ? "destructive" : "secondary"}
                              className="text-[10px]"
                            >
                              {cron.last_status}
                            </Badge>
                          )}
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}
        </CardContent>
      </Card>
    </div>
  )
}
