import {
  ArrowSquareOutIcon,
  CaretDownIcon,
  GitBranchIcon,
  PencilSimpleIcon,
  PlayIcon,
  SparkleIcon,
  TerminalIcon,
  TrashIcon,
} from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Link } from "@tanstack/react-router"
import { useState } from "react"

import { HighlightedCodeBlock } from "@/components/MarkdownMessage"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible"
import { Skeleton } from "@/components/ui/skeleton"
import { Switch } from "@/components/ui/switch"
import { ApiClientError, type CronRecord, api } from "@/lib/api"

import { NOTIFY_ITEMS, formatIso, statusVariant } from "./cron-shared"

export function CronCard({
  cron,
  onEdit,
  onFlash,
  onError,
}: {
  cron: CronRecord
  onEdit: () => void
  onFlash: (msg: string) => void
  onError: (msg: string) => void
}) {
  const queryClient = useQueryClient()
  const [logsOpen, setLogsOpen] = useState(false)

  const detailQuery = useQuery({
    queryKey: ["cron", cron.id],
    queryFn: () => api.getCron(cron.id),
    enabled: logsOpen,
    refetchInterval: logsOpen ? 3000 : false,
  })

  const toggleMutation = useMutation({
    mutationFn: (enabled: boolean) => api.updateCron(cron.id, { enabled }),
    onSuccess: (updated) => {
      queryClient.invalidateQueries({ queryKey: ["crons"] })
      onFlash(updated.enabled ? `Resumed '${updated.name}'.` : `Paused '${updated.name}'.`)
    },
    onError: (err) => {
      onError(err instanceof ApiClientError ? err.message : "Failed to update cron")
    },
  })

  const runMutation = useMutation({
    mutationFn: () => api.runCronNow(cron.id),
    onSuccess: () => {
      setLogsOpen(true)
      queryClient.invalidateQueries({ queryKey: ["crons"] })
      queryClient.invalidateQueries({ queryKey: ["cron", cron.id] })
      onFlash(`Triggered '${cron.name}' now.`)
    },
    onError: (err) => {
      onError(err instanceof ApiClientError ? err.message : "Failed to trigger cron")
    },
  })

  const deleteMutation = useMutation({
    mutationFn: () => api.deleteCron(cron.id),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["crons"] })
      onFlash(`Deleted '${cron.name}'.`)
    },
    onError: (err) => {
      onError(err instanceof ApiClientError ? err.message : "Failed to delete cron")
    },
  })

  const runs = detailQuery.data?.runs ?? []

  return (
    <Card>
      <CardHeader className="gap-2 pb-3">
        <div className="flex flex-wrap items-start justify-between gap-2">
          <div className="min-w-0 space-y-1">
            <div className="flex flex-wrap items-center gap-2">
              <CardTitle className="text-base">{cron.name}</CardTitle>
              <Badge variant="outline" className="gap-1 font-mono text-[10px]">
                {cron.kind === "prompt" ? (
                  <SparkleIcon className="size-3" />
                ) : cron.kind === "code" ? (
                  <GitBranchIcon className="size-3" />
                ) : (
                  <TerminalIcon className="size-3" />
                )}
                {cron.kind}
              </Badge>
              {cron.last_status && (
                <Badge variant={statusVariant(cron.last_status)} className="text-[10px]">
                  {cron.last_status}
                </Badge>
              )}
              {!cron.enabled && (
                <Badge variant="outline" className="text-[10px] text-muted-foreground">
                  paused
                </Badge>
              )}
            </div>
            <CardDescription className="flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-[11px]">
              <span>
                {cron.schedule} ({cron.timezone})
              </span>
              <span>Next: {formatIso(cron.next_run_at, cron.timezone)}</span>
              {cron.last_run_at && <span>Last: {formatIso(cron.last_run_at)}</span>}
            </CardDescription>
          </div>

          <div className="flex items-center gap-1.5">
            <Switch
              aria-label={cron.enabled ? `Pause ${cron.name}` : `Resume ${cron.name}`}
              checked={cron.enabled}
              disabled={toggleMutation.isPending}
              onCheckedChange={(checked) => toggleMutation.mutate(checked)}
            />
            <Button
              type="button"
              variant="secondary"
              size="xs"
              disabled={runMutation.isPending || cron.last_status === "running"}
              onClick={() => runMutation.mutate()}
            >
              <PlayIcon className="size-3.5" weight="fill" />
              <span>Run now</span>
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              aria-label={`Edit ${cron.name}`}
              onClick={onEdit}
            >
              <PencilSimpleIcon className="size-3.5" />
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              aria-label={`Delete ${cron.name}`}
              disabled={deleteMutation.isPending}
              onClick={() => {
                if (!window.confirm(`Supprimer le cron « ${cron.name} » ?`)) return
                deleteMutation.mutate()
              }}
            >
              <TrashIcon className="size-3.5 text-muted-foreground hover:text-destructive" />
            </Button>
          </div>
        </div>
      </CardHeader>

      <CardContent className="space-y-3 pt-0">
        <div className="rounded-md border border-border bg-muted/25 px-3 py-2 text-xs">
          {cron.payload.kind === "prompt" ? (
            <div className="space-y-1">
              <p className="line-clamp-2 text-foreground">{cron.payload.prompt}</p>
              <div className="flex flex-wrap items-center gap-2 text-[11px] text-muted-foreground">
                {cron.payload.preflight && (
                  <span className="font-mono">preflight: {cron.payload.preflight}</span>
                )}
                {cron.payload.skills.length > 0 && (
                  <span>skills: {cron.payload.skills.join(", ")}</span>
                )}
                <span>notify: {NOTIFY_ITEMS[cron.notify_policy]}</span>
                {cron.notify_group && <span>group: {cron.notify_group}</span>}
                {cron.hide_from_sessions && <span>hidden from sessions</span>}
              </div>
            </div>
          ) : cron.payload.kind === "code" ? (
            <div className="space-y-1">
              <p className="text-foreground">Automated GitHub issue orchestration cycle</p>
              <div className="flex flex-wrap items-center gap-2 text-[11px] text-muted-foreground">
                <span>0 tokens</span>
                {cron.payload.dry_run && <span>dry-run</span>}
                {cron.payload.no_cleanup && <span>no cleanup</span>}
                {cron.payload.max_per_run != null && (
                  <span>max per run: {cron.payload.max_per_run}</span>
                )}
                <span>notify: {NOTIFY_ITEMS[cron.notify_policy]}</span>
                {cron.notify_group && <span>group: {cron.notify_group}</span>}
                {cron.hide_from_sessions && <span>hidden from sessions</span>}
              </div>
            </div>
          ) : (
            <div className="space-y-1">
              <p className="truncate font-mono text-foreground">{cron.payload.command}</p>
              <div className="flex flex-wrap items-center gap-2 text-[11px] text-muted-foreground">
                <span>0 tokens</span>
                {cron.payload.cwd && <span className="font-mono">cwd: {cron.payload.cwd}</span>}
                <span>notify: {NOTIFY_ITEMS[cron.notify_policy]}</span>
                {cron.notify_group && <span>group: {cron.notify_group}</span>}
                {cron.hide_from_sessions && <span>hidden from sessions</span>}
              </div>
            </div>
          )}
        </div>

        <Collapsible open={logsOpen} onOpenChange={setLogsOpen}>
          <CollapsibleTrigger className="flex items-center gap-1.5 text-xs font-medium text-muted-foreground hover:text-foreground">
            <CaretDownIcon
              className={`size-3.5 transition-transform ${logsOpen ? "rotate-180" : ""}`}
            />
            <span>Run history & logs</span>
          </CollapsibleTrigger>
          <CollapsibleContent className="mt-2 space-y-2">
            {detailQuery.isLoading ? (
              <Skeleton className="h-16 w-full rounded-lg" />
            ) : runs.length === 0 ? (
              <p className="text-xs text-muted-foreground">
                No runs recorded yet. Click <strong>Run now</strong> to test it.
              </p>
            ) : (
              runs.map((run) => (
                <div
                  key={run.id}
                  className="space-y-2 rounded-lg border border-border bg-muted/15 p-2.5 text-xs"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <Badge variant={statusVariant(run.status)} className="text-[10px]">
                        {run.status}
                      </Badge>
                      <span className="font-mono text-[11px] text-muted-foreground">
                        {formatIso(run.started_at)}
                      </span>
                      {run.exit_code !== null && (
                        <span className="font-mono text-[11px] text-muted-foreground">
                          exit {run.exit_code}
                        </span>
                      )}
                    </div>
                    {run.session_id && (
                      <Link
                        to="/sessions/$sessionId"
                        params={{ sessionId: run.session_id }}
                        className="inline-flex items-center gap-1 text-[11px] text-primary underline underline-offset-2"
                      >
                        <span>Open session</span>
                        <ArrowSquareOutIcon className="size-3" />
                      </Link>
                    )}
                  </div>
                  {run.output_excerpt && (
                    <HighlightedCodeBlock
                      code={run.output_excerpt}
                      language="ansi"
                      wrap
                      contentClassName="max-h-48"
                    />
                  )}
                </div>
              ))
            )}
          </CollapsibleContent>
        </Collapsible>
      </CardContent>
    </Card>
  )
}
