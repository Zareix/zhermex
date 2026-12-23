import {
  ArrowCounterClockwiseIcon,
  ClockCounterClockwiseIcon,
  EyeIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useState } from "react"

import { Alert, AlertDescription } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import {
  CodeBlock,
  CodeBlockActions,
  CodeBlockContent,
  CodeBlockCopyButton,
  CodeBlockHeader,
  CodeBlockLine,
  CodeBlockTitle,
} from "@/components/ui/code-block"
import {
  ResponsiveDialog,
  ResponsiveDialogBody,
  ResponsiveDialogContent,
  ResponsiveDialogDescription,
  ResponsiveDialogFooter,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
} from "@/components/ui/responsive-dialog"
import { Skeleton } from "@/components/ui/skeleton"
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs"
import {
  ApiClientError,
  type ContentRevisionMeta,
  type RevisionDiffCompare,
  type RevisionKind,
  api,
} from "@/lib/api"
import { cn } from "@/lib/utils"

interface RevisionHistoryProps {
  kind: RevisionKind
  target: string
  onRestored?: () => void
}

const SOURCE_LABELS: Record<string, { label: string; className: string }> = {
  manual: { label: "Manual", className: "border-border text-muted-foreground" },
  requested: { label: "Agent", className: "border-sky-500/40 text-sky-600 dark:text-sky-400" },
  proactive: {
    label: "Proactive",
    className: "border-amber-500/40 text-amber-600 dark:text-amber-400",
  },
  restore: {
    label: "Restore",
    className: "border-violet-500/40 text-violet-600 dark:text-violet-400",
  },
}

const ACTION_LABELS: Record<string, string> = {
  created: "Created",
  updated: "Updated",
  deleted: "Deleted",
  restored: "Restored",
}

function formatTimestamp(raw: string) {
  const date = new Date(raw)
  if (Number.isNaN(date.getTime())) return raw
  return date.toLocaleString(undefined, {
    year: "numeric",
    month: "short",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  })
}

function isDeletedRevision(rev: ContentRevisionMeta) {
  return rev.action === "deleted"
}

function DiffLines({ diff }: { diff: string }) {
  const lines = diff.split("\n")
  if (lines.at(-1) === "") lines.pop()
  return (
    <CodeBlock size="sm">
      <CodeBlockHeader className="border-b border-border/60 bg-muted/30 pb-2">
        <CodeBlockTitle>Diff</CodeBlockTitle>
        <CodeBlockActions>
          <CodeBlockCopyButton value={lines.map((line) => line.slice(1)).join("\n")} />
        </CodeBlockActions>
      </CodeBlockHeader>
      <CodeBlockContent lineNumbers className="max-h-96">
        {lines.map((line, i) => {
          const variant = line.startsWith("+")
            ? "added"
            : line.startsWith("-")
              ? "removed"
              : "default"
          return (
            <CodeBlockLine key={i} variant={variant}>
              {line.slice(1)}
            </CodeBlockLine>
          )
        })}
      </CodeBlockContent>
    </CodeBlock>
  )
}

export function RevisionHistory({ kind, target, onRestored }: RevisionHistoryProps) {
  const queryClient = useQueryClient()
  const [selected, setSelected] = useState<ContentRevisionMeta | null>(null)
  const [compare, setCompare] = useState<RevisionDiffCompare>("previous")
  const [error, setError] = useState<string | null>(null)

  const revisionsQuery = useQuery({
    queryKey: ["revisions", kind, target],
    queryFn: () => api.listRevisions(kind, target),
    enabled: Boolean(target),
  })

  const diffQuery = useQuery({
    queryKey: ["revision-diff", selected?.id, compare],
    queryFn: () => api.diffRevision(selected!.id, compare),
    enabled: Boolean(selected),
    staleTime: 0,
  })

  const restoreMutation = useMutation({
    mutationFn: (id: string) => api.restoreRevision(id),
    onSuccess: () => {
      setSelected(null)
      setError(null)
      queryClient.invalidateQueries({ queryKey: ["revisions", kind, target] })
      queryClient.invalidateQueries({ queryKey: ["revision-diff"] })
      onRestored?.()
    },
    onError: (err) => {
      setError(err instanceof ApiClientError ? err.message : "Failed to restore revision")
    },
  })

  const revisions = revisionsQuery.data ?? []

  return (
    <>
      <Card>
        <CardHeader>
          <div className="flex items-center gap-2">
            <ClockCounterClockwiseIcon className="size-4 text-muted-foreground" />
            <CardTitle className="text-sm">Version history</CardTitle>
          </div>
          <CardDescription>
            Every edit — manual, agent, proactive reflection or restore — is snapshotted in the
            profile database. The newest 50 revisions per target are kept.
          </CardDescription>
        </CardHeader>
        <CardContent>
          {revisionsQuery.isLoading ? (
            <Skeleton className="h-24 w-full rounded-lg" />
          ) : revisionsQuery.isError ? (
            <Alert variant="destructive">
              <WarningCircleIcon className="size-4" />
              <AlertDescription>
                {revisionsQuery.error instanceof ApiClientError
                  ? revisionsQuery.error.message
                  : "Failed to load revision history"}
              </AlertDescription>
            </Alert>
          ) : revisions.length === 0 ? (
            <p className="text-xs text-muted-foreground">
              No revisions recorded yet. The next edit will create one.
            </p>
          ) : (
            <ul className="divide-y">
              {revisions.map((rev) => {
                const source = SOURCE_LABELS[rev.source] ?? {
                  label: rev.source,
                  className: "border-border text-muted-foreground",
                }
                return (
                  <li
                    key={rev.id}
                    className="flex flex-wrap items-center gap-2 py-2 first:pt-0 last:pb-0"
                  >
                    <div className="min-w-0 flex-1 space-y-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <Badge
                          variant={isDeletedRevision(rev) ? "destructive" : "secondary"}
                          className="text-[10px]"
                        >
                          {ACTION_LABELS[rev.action] ?? rev.action}
                        </Badge>
                        <Badge variant="outline" className={cn("text-[10px]", source.className)}>
                          {source.label}
                        </Badge>
                        <span className="text-xs text-muted-foreground">
                          {formatTimestamp(rev.created_at)}
                        </span>
                      </div>
                      <div className="flex flex-wrap items-center gap-2 text-[11px] text-muted-foreground">
                        <span>
                          {rev.files_count} file{rev.files_count === 1 ? "" : "s"}
                        </span>
                        <span>{rev.size_bytes.toLocaleString()} B</span>
                        {rev.session_id && (
                          <span title={rev.session_id} className="font-mono">
                            session {rev.session_id.slice(0, 8)}
                          </span>
                        )}
                        {rev.run_id && (
                          <span title={rev.run_id} className="font-mono">
                            run {rev.run_id.slice(0, 8)}
                          </span>
                        )}
                      </div>
                    </div>
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => {
                        setError(null)
                        setCompare("previous")
                        setSelected(rev)
                      }}
                    >
                      <EyeIcon className="size-4" />
                      <span>Diff &amp; restore</span>
                    </Button>
                  </li>
                )
              })}
            </ul>
          )}
        </CardContent>
      </Card>

      <ResponsiveDialog
        open={Boolean(selected)}
        onOpenChange={(open) => {
          if (!open) {
            setSelected(null)
            setError(null)
          }
        }}
      >
        <ResponsiveDialogContent className="md:max-w-3xl">
          <ResponsiveDialogHeader>
            <ResponsiveDialogTitle>Compare &amp; restore</ResponsiveDialogTitle>
            <ResponsiveDialogDescription>
              {selected &&
                `${formatTimestamp(selected.created_at)} · ${ACTION_LABELS[selected.action] ?? selected.action} · ${
                  (SOURCE_LABELS[selected.source] ?? { label: selected.source }).label
                }`}
              .{" "}
              {compare === "previous"
                ? "Showing changes introduced by this revision: previous (-) versus this revision (+)."
                : "Showing current content (-) versus this revision (+)."}
            </ResponsiveDialogDescription>
          </ResponsiveDialogHeader>
          <ResponsiveDialogBody className="space-y-3">
            <Tabs
              value={compare}
              onValueChange={(value) => setCompare(value as RevisionDiffCompare)}
            >
              <TabsList>
                <TabsTrigger value="previous">Changes in revision</TabsTrigger>
                <TabsTrigger value="current">Diff vs current</TabsTrigger>
              </TabsList>
            </Tabs>
            {error && (
              <Alert variant="destructive">
                <WarningCircleIcon className="size-4" />
                <AlertDescription>{error}</AlertDescription>
              </Alert>
            )}
            {diffQuery.isLoading ? (
              <Skeleton className="h-48 w-full rounded-lg" />
            ) : diffQuery.isError ? (
              <Alert variant="destructive">
                <WarningCircleIcon className="size-4" />
                <AlertDescription>
                  {diffQuery.error instanceof ApiClientError
                    ? diffQuery.error.message
                    : "Failed to load diff"}
                </AlertDescription>
              </Alert>
            ) : (diffQuery.data?.files.length ?? 0) === 0 ? (
              <p className="text-sm text-muted-foreground">
                {compare === "previous"
                  ? "No changes recorded in this revision."
                  : "No differences with the current version."}
              </p>
            ) : (
              diffQuery.data?.files.map((file) => (
                <div key={file.path} className="space-y-1.5">
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-xs font-medium">{file.path}</span>
                    <Badge variant="outline" className="text-[10px]">
                      {file.status}
                    </Badge>
                  </div>
                  <DiffLines diff={file.diff} />
                </div>
              ))
            )}
          </ResponsiveDialogBody>
          <ResponsiveDialogFooter>
            <Button
              variant="outline"
              onClick={() => {
                setSelected(null)
                setError(null)
              }}
            >
              Close
            </Button>
            <Button
              disabled={!selected || restoreMutation.isPending}
              onClick={() => {
                if (!selected) return
                if (!window.confirm("Restore this version? A new revision will be created.")) return
                restoreMutation.mutate(selected.id)
              }}
            >
              <ArrowCounterClockwiseIcon className="size-4" />
              <span>{restoreMutation.isPending ? "Restoring..." : "Restore this version"}</span>
            </Button>
          </ResponsiveDialogFooter>
        </ResponsiveDialogContent>
      </ResponsiveDialog>
    </>
  )
}
