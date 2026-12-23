import {
  ArrowClockwiseIcon,
  ArrowSquareOutIcon,
  ChatCircleTextIcon,
  CheckCircleIcon,
  GitBranchIcon,
  GitPullRequestIcon,
  MinusCircleIcon,
  PlayIcon,
  PlusIcon,
  ProhibitIcon,
  RocketLaunchIcon,
  TerminalWindowIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Link } from "@tanstack/react-router"
import { useEffect, useMemo, useRef, useState } from "react"

import { Alert, AlertDescription } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  ResponsiveDialog,
  ResponsiveDialogBody,
  ResponsiveDialogContent,
  ResponsiveDialogDescription,
  ResponsiveDialogFooter,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
} from "@/components/ui/responsive-dialog"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Skeleton } from "@/components/ui/skeleton"
import { Textarea } from "@/components/ui/textarea"
import { useToast } from "@/components/ui/toast"
import {
  ApiClientError,
  type CodeIssueStatus,
  type CodeLaunchOutcome,
  type CodeRepoConfig,
  type CodeThreadLaunch,
  type CodeThreadLaunchOutcome,
  type CodeTier,
  type EvaluatedIssue,
  type TierPreference,
  type WorkerSkillInfo,
  api,
  setActiveProfileSlug,
  setLastCodeProfileSlug,
} from "@/lib/api"
import { pickCompatibleCodeProfile, useAuthStatus, useProfiles } from "@/lib/useProfiles"

const TIER_ITEMS: Record<TierPreference, string> = {
  auto: "Auto (from issue labels)",
  low: "Low tier",
  high: "High tier",
}

function formatTimestamp(iso: string | null): string {
  if (!iso) return "—"
  try {
    return new Date(iso).toLocaleString(undefined, {
      month: "short",
      day: "numeric",
      hour: "2-digit",
      minute: "2-digit",
    })
  } catch {
    return iso
  }
}

const STATUS_META: Record<
  CodeIssueStatus,
  { label: string; textClass: string; iconClass: string }
> = {
  eligible: {
    label: "Eligible",
    textClass: "text-emerald-600 dark:text-emerald-400 font-medium",
    iconClass: "text-emerald-600 dark:text-emerald-400",
  },
  relaunch_due: {
    label: "Relaunch due",
    textClass: "text-amber-600 dark:text-amber-400 font-medium",
    iconClass: "text-amber-600 dark:text-amber-400",
  },
  launched: {
    label: "Launched",
    textClass: "text-sky-600 dark:text-sky-400 font-medium",
    iconClass: "text-sky-600 dark:text-sky-400",
  },
  pr_open: {
    label: "PR open",
    textClass: "text-violet-600 dark:text-violet-400 font-medium",
    iconClass: "text-violet-600 dark:text-violet-400",
  },
  failed: {
    label: "Failed",
    textClass: "text-destructive font-medium",
    iconClass: "text-destructive",
  },
  skipped: {
    label: "Skipped",
    textClass: "text-muted-foreground",
    iconClass: "text-muted-foreground",
  },
  blocked: {
    label: "Blocked",
    textClass: "text-muted-foreground",
    iconClass: "text-muted-foreground",
  },
}

function StatusIcon({ status }: { status: CodeIssueStatus }) {
  const cls = `size-4 shrink-0 ${STATUS_META[status].iconClass}`
  switch (status) {
    case "eligible":
      return <CheckCircleIcon className={cls} weight="fill" />
    case "relaunch_due":
      return <ArrowClockwiseIcon className={cls} />
    case "launched":
      return <RocketLaunchIcon className={cls} weight="fill" />
    case "pr_open":
      return <GitPullRequestIcon className={cls} />
    case "failed":
      return <WarningCircleIcon className={cls} weight="fill" />
    case "skipped":
      return <MinusCircleIcon className={cls} />
    case "blocked":
      return <ProhibitIcon className={cls} />
  }
}

function IssueRow({
  issue,
  onLaunch,
}: {
  issue: EvaluatedIssue
  onLaunch: (issue: EvaluatedIssue) => void
}) {
  const isMuted = issue.status === "skipped" || issue.status === "blocked"
  const meta = STATUS_META[issue.status]
  const reasonParts: string[] = []
  if (issue.status_reason) reasonParts.push(issue.status_reason)
  if (issue.blocked_by.length > 0) {
    reasonParts.push(`Blocked by ${issue.blocked_by.map((n) => `#${n}`).join(", ")}`)
  }
  const reasonText = reasonParts.join(" · ")

  return (
    <div className="px-4 py-3 transition-colors hover:bg-muted/30">
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 flex-1 items-start gap-2.5">
          <div className="pt-0.5">
            <StatusIcon status={issue.status} />
          </div>

          <div className="min-w-0 flex-1 space-y-1">
            <div className="flex flex-wrap items-baseline gap-x-1.5 gap-y-0.5">
              <a
                href={issue.url}
                target="_blank"
                rel="noreferrer"
                className={`text-sm font-medium hover:text-primary hover:underline ${
                  isMuted ? "text-muted-foreground" : "text-foreground"
                }`}
              >
                {issue.title}
              </a>
              <span className="font-mono text-xs text-muted-foreground">#{issue.number}</span>
            </div>

            <div className="flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-xs text-muted-foreground">
              <span className={meta.textClass}>{meta.label}</span>
              {isMuted && reasonText && (
                <>
                  <span aria-hidden="true">·</span>
                  <span>{reasonText}</span>
                </>
              )}
              <span aria-hidden="true">·</span>
              <span>by {issue.author}</span>
              {issue.human_comments_count > 0 && (
                <>
                  <span aria-hidden="true">·</span>
                  <span className="inline-flex items-center gap-1">
                    <ChatCircleTextIcon className="size-3.5" />
                    <span>{issue.human_comments_count}</span>
                  </span>
                </>
              )}
              {issue.open_pr_url && issue.open_pr_number != null && (
                <>
                  <span aria-hidden="true">·</span>
                  <a
                    href={issue.open_pr_url}
                    target="_blank"
                    rel="noreferrer"
                    className="inline-flex items-center gap-0.5 font-medium text-violet-600 hover:underline dark:text-violet-400"
                  >
                    <span>PR #{issue.open_pr_number}</span>
                    <ArrowSquareOutIcon className="size-3" />
                  </a>
                </>
              )}
              {issue.thread_url && (
                <>
                  <span aria-hidden="true">·</span>
                  <a
                    href={issue.thread_url}
                    target="_blank"
                    rel="noreferrer"
                    className="inline-flex items-center gap-0.5 font-medium text-primary hover:underline"
                  >
                    <span>Thread</span>
                    <ArrowSquareOutIcon className="size-3" />
                  </a>
                </>
              )}
              {issue.launched_at && (
                <>
                  <span aria-hidden="true">·</span>
                  <span>
                    Launched {formatTimestamp(issue.launched_at)}
                    {issue.launch_count > 1 ? ` ×${issue.launch_count}` : ""}
                  </span>
                </>
              )}
            </div>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <span
            title={issue.model}
            className={
              issue.tier === "high"
                ? "inline-flex items-center rounded-md bg-primary/10 px-1.5 py-0.5 text-[11px] font-medium text-primary"
                : "inline-flex items-center rounded-md border border-border px-1.5 py-0.5 text-[11px] font-medium text-muted-foreground"
            }
          >
            {issue.tier === "high" ? "High" : "Low"}
          </span>
          <Button type="button" variant="outline" size="xs" onClick={() => onLaunch(issue)}>
            <RocketLaunchIcon className="size-3.5" />
            <span>Launch</span>
          </Button>
        </div>
      </div>

      {issue.last_error && (
        <div className="mt-2 ml-6.5 flex items-start gap-1.5 rounded-md border border-destructive/30 bg-destructive/10 px-2.5 py-1.5 text-xs text-destructive">
          <WarningCircleIcon className="mt-0.5 size-3.5 shrink-0" />
          <span className="min-w-0 break-words">{issue.last_error}</span>
        </div>
      )}
    </div>
  )
}

function LaunchIssueDialog({
  issue,
  open,
  onOpenChange,
  onLaunched,
}: {
  issue: EvaluatedIssue | null
  open: boolean
  onOpenChange: (open: boolean) => void
  onLaunched: (outcome: CodeLaunchOutcome) => void
}) {
  const queryClient = useQueryClient()
  const [tier, setTier] = useState<TierPreference>("auto")
  const [confirmPrOpen, setConfirmPrOpen] = useState(false)
  const [errorMsg, setErrorMsg] = useState<string | null>(null)

  const hasOpenPr = issue != null && (issue.status === "pr_open" || issue.open_pr_number != null)

  function resetAndClose() {
    setTier("auto")
    setConfirmPrOpen(false)
    setErrorMsg(null)
    onOpenChange(false)
  }

  const launchMutation = useMutation({
    mutationFn: () => {
      if (!issue) throw new Error("No issue selected")
      return api.launchCodeIssue({
        repo: issue.repo,
        issue_number: issue.number,
        tier,
        force: hasOpenPr ? true : undefined,
      })
    },
    onSuccess: (outcome) => {
      resetAndClose()
      queryClient.invalidateQueries({ queryKey: ["code-issues"] })
      onLaunched(outcome)
    },
    onError: (err) => {
      setErrorMsg(err instanceof ApiClientError ? err.message : "Failed to launch issue")
    },
  })

  return (
    <ResponsiveDialog
      open={open}
      onOpenChange={(next) => {
        if (!next) {
          resetAndClose()
        } else {
          onOpenChange(true)
        }
      }}
    >
      <ResponsiveDialogContent className="sm:max-w-lg">
        <ResponsiveDialogHeader>
          <ResponsiveDialogTitle>Launch Code Thread</ResponsiveDialogTitle>
          <ResponsiveDialogDescription>
            {issue ? `${issue.repo}#${issue.number} · ${issue.t3_project}` : ""}
          </ResponsiveDialogDescription>
        </ResponsiveDialogHeader>

        {issue && (
          <ResponsiveDialogBody className="space-y-4">
            <div className="space-y-1.5 rounded-lg border border-border bg-muted/25 p-3 text-xs">
              <p className="text-sm font-medium text-foreground">{issue.title}</p>
              <div className="flex flex-wrap items-center gap-2 text-muted-foreground">
                <Badge variant="outline" className="font-mono text-[10px]">
                  detected tier:{issue.tier}
                </Badge>
                <span className="font-mono text-[11px]">{issue.model}</span>
              </div>
            </div>

            {hasOpenPr && (
              <Alert variant="destructive">
                <WarningCircleIcon className="size-4" />
                <AlertDescription className="space-y-2 text-xs">
                  <p>
                    PR {issue.open_pr_number != null ? `#${issue.open_pr_number}` : ""} is already
                    open for this issue. Launching another run may create duplicate work.
                  </p>
                  <label className="flex cursor-pointer items-center gap-2 font-medium text-foreground">
                    <input
                      type="checkbox"
                      checked={confirmPrOpen}
                      onChange={(e) => setConfirmPrOpen(e.target.checked)}
                      className="size-4 rounded border-border accent-primary"
                    />
                    <span>
                      I confirm launching a new run even though PR{" "}
                      {issue.open_pr_number != null ? `#${issue.open_pr_number}` : ""} is open
                    </span>
                  </label>
                </AlertDescription>
              </Alert>
            )}

            <Field>
              <FieldLabel htmlFor="launch-tier">Tier override</FieldLabel>
              <Select
                value={tier}
                items={TIER_ITEMS}
                onValueChange={(val) => val && setTier(val as TierPreference)}
              >
                <SelectTrigger id="launch-tier" className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="auto">Auto (from issue labels)</SelectItem>
                  <SelectItem value="low">Low tier</SelectItem>
                  <SelectItem value="high">High tier</SelectItem>
                </SelectContent>
              </Select>
            </Field>

            {errorMsg && (
              <Alert variant="destructive">
                <WarningCircleIcon className="size-4" />
                <AlertDescription>{errorMsg}</AlertDescription>
              </Alert>
            )}
          </ResponsiveDialogBody>
        )}

        <ResponsiveDialogFooter>
          <Button type="button" variant="outline" onClick={resetAndClose}>
            Cancel
          </Button>
          <Button
            type="button"
            disabled={launchMutation.isPending || (hasOpenPr && !confirmPrOpen)}
            onClick={() => launchMutation.mutate()}
          >
            <RocketLaunchIcon className="size-4" />
            <span>{launchMutation.isPending ? "Launching..." : "Launch thread"}</span>
          </Button>
        </ResponsiveDialogFooter>
      </ResponsiveDialogContent>
    </ResponsiveDialog>
  )
}

interface SkillMentionMatch {
  start: number
  end: number
  query: string
}

function findActiveSkillMention(text: string, cursor: number): SkillMentionMatch | null {
  if (cursor <= 0 || cursor > text.length) return null
  let i = cursor
  while (i > 0 && /[A-Za-z0-9_-]/.test(text[i - 1])) {
    i -= 1
  }
  if (i === 0 || text[i - 1] !== "$") return null
  const dollarIdx = i - 1
  if (dollarIdx > 0 && !/\s/.test(text[dollarIdx - 1])) return null
  return {
    start: dollarIdx,
    end: cursor,
    query: text.slice(i, cursor),
  }
}

function ThreadRow({ thread }: { thread: CodeThreadLaunch }) {
  const isFailed = thread.status === "failed"
  return (
    <div className="px-4 py-3 transition-colors hover:bg-muted/30">
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 flex-1 items-start gap-2.5">
          <div className="pt-0.5">
            {isFailed ? (
              <WarningCircleIcon className="size-4 shrink-0 text-destructive" weight="fill" />
            ) : (
              <RocketLaunchIcon
                className="size-4 shrink-0 text-sky-600 dark:text-sky-400"
                weight="fill"
              />
            )}
          </div>

          <div className="min-w-0 flex-1 space-y-1">
            <div className="flex flex-wrap items-baseline gap-x-1.5 gap-y-0.5">
              <span className="text-sm font-medium text-foreground">{thread.title}</span>
            </div>

            <div className="flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-xs text-muted-foreground">
              <span className="font-mono text-foreground/80">{thread.repo}</span>
              <span aria-hidden="true">·</span>
              <span className="font-mono text-[11px]">{thread.model}</span>
              <span aria-hidden="true">·</span>
              <span>{formatTimestamp(thread.launched_at)}</span>
              {thread.thread_url && (
                <>
                  <span aria-hidden="true">·</span>
                  <a
                    href={thread.thread_url}
                    target="_blank"
                    rel="noreferrer"
                    className="inline-flex items-center gap-0.5 font-medium text-primary hover:underline"
                  >
                    <span>Thread</span>
                    <ArrowSquareOutIcon className="size-3" />
                  </a>
                </>
              )}
            </div>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <span
            title={thread.model}
            className={
              thread.tier === "high"
                ? "inline-flex items-center rounded-md bg-primary/10 px-1.5 py-0.5 text-[11px] font-medium text-primary"
                : "inline-flex items-center rounded-md border border-border px-1.5 py-0.5 text-[11px] font-medium text-muted-foreground"
            }
          >
            {thread.tier === "high" ? "High" : "Low"}
          </span>
        </div>
      </div>

      {thread.error && (
        <div className="mt-2 ml-6.5 flex items-start gap-1.5 rounded-md border border-destructive/30 bg-destructive/10 px-2.5 py-1.5 text-xs text-destructive">
          <WarningCircleIcon className="mt-0.5 size-3.5 shrink-0" />
          <span className="min-w-0 break-words">{thread.error}</span>
        </div>
      )}
    </div>
  )
}

function NewThreadDialog({
  open,
  onOpenChange,
  repos,
  defaultRepo,
  models,
  activeProfileSlug,
  onLaunched,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  repos: CodeRepoConfig[]
  defaultRepo: string
  models?: { low: string; high: string }
  activeProfileSlug?: string
  onLaunched: (outcome: CodeThreadLaunchOutcome) => void
}) {
  const queryClient = useQueryClient()
  const textareaRef = useRef<HTMLTextAreaElement | null>(null)

  const [repo, setRepo] = useState(defaultRepo)
  const [title, setTitle] = useState("")
  const [prompt, setPrompt] = useState("")
  const [tier, setTier] = useState<CodeTier>("low")
  const [dryRun, setDryRun] = useState(false)
  const [errorMsg, setErrorMsg] = useState<string | null>(null)
  const [dryRunPreview, setDryRunPreview] = useState<CodeThreadLaunchOutcome | null>(null)

  const [cursor, setCursor] = useState<number>(0)
  const [mentionDismissed, setMentionDismissed] = useState(false)
  const [activeSkillIdx, setActiveSkillIdx] = useState(0)

  const repoItems = useMemo(() => Object.fromEntries(repos.map((r) => [r.repo, r.repo])), [repos])
  const selectedRepoCfg = useMemo(() => repos.find((r) => r.repo === repo), [repos, repo])

  const threadTierItems = useMemo(
    () => ({
      low: models?.low ? `Low tier (${models.low})` : "Low tier",
      high: models?.high ? `High tier (${models.high})` : "High tier",
    }),
    [models],
  )

  const skillsQuery = useQuery({
    queryKey: ["code-skills", activeProfileSlug ?? "__active__", repo, tier],
    queryFn: () => api.listCodeSkills(repo, tier),
    enabled: open && Boolean(repo),
    retry: false,
    staleTime: 60_000,
  })

  const availableSkills: WorkerSkillInfo[] = useMemo(
    () => (skillsQuery.isError ? [] : (skillsQuery.data ?? [])),
    [skillsQuery.data, skillsQuery.isError],
  )

  const activeMention = useMemo(
    () => (mentionDismissed ? null : findActiveSkillMention(prompt, cursor)),
    [prompt, cursor, mentionDismissed],
  )

  const filteredSkills = useMemo(() => {
    if (!activeMention || availableSkills.length === 0) return []
    const q = activeMention.query.toLowerCase()
    if (!q) return availableSkills
    return availableSkills
      .filter((s) => s.name.toLowerCase().includes(q) || s.description.toLowerCase().includes(q))
      .sort((a, b) => {
        const aStarts = a.name.toLowerCase().startsWith(q) ? 0 : 1
        const bStarts = b.name.toLowerCase().startsWith(q) ? 0 : 1
        return aStarts - bStarts || a.name.localeCompare(b.name)
      })
  }, [activeMention, availableSkills])

  const clampedSkillIdx =
    filteredSkills.length === 0 ? 0 : Math.min(activeSkillIdx, filteredSkills.length - 1)

  function insertSkill(skill: WorkerSkillInfo) {
    if (!activeMention) return
    const inserted = `$${skill.name} `
    const nextPrompt =
      prompt.slice(0, activeMention.start) + inserted + prompt.slice(activeMention.end)
    const nextCursor = activeMention.start + inserted.length
    setPrompt(nextPrompt)
    setCursor(nextCursor)
    setMentionDismissed(false)
    setActiveSkillIdx(0)
    requestAnimationFrame(() => {
      const el = textareaRef.current
      if (el) {
        el.focus()
        el.setSelectionRange(nextCursor, nextCursor)
      }
    })
  }

  function resetAndClose() {
    setRepo(defaultRepo)
    setTitle("")
    setPrompt("")
    setTier("low")
    setDryRun(false)
    setErrorMsg(null)
    setDryRunPreview(null)
    setCursor(0)
    setMentionDismissed(false)
    setActiveSkillIdx(0)
    onOpenChange(false)
  }

  const launchMutation = useMutation({
    mutationFn: () =>
      api.launchCodeThread({
        repo,
        title: title.trim(),
        prompt,
        tier,
        dry_run: dryRun,
      }),
    onSuccess: (outcome) => {
      setErrorMsg(null)
      if (outcome.dry_run) {
        setDryRunPreview(outcome)
        return
      }
      queryClient.invalidateQueries({ queryKey: ["code-threads"] })
      if (outcome.status === "failed") {
        setErrorMsg(outcome.error ?? "Failed to launch thread")
        return
      }
      resetAndClose()
      onLaunched(outcome)
    },
    onError: (err) => {
      setDryRunPreview(null)
      setErrorMsg(err instanceof ApiClientError ? err.message : "Failed to launch thread")
    },
  })

  const canSubmit = Boolean(repo && title.trim() && prompt.trim()) && !launchMutation.isPending

  return (
    <ResponsiveDialog
      open={open}
      onOpenChange={(next) => {
        if (!next) {
          resetAndClose()
        } else {
          onOpenChange(true)
        }
      }}
    >
      <ResponsiveDialogContent className="sm:max-w-lg">
        <ResponsiveDialogHeader>
          <ResponsiveDialogTitle>New Code Thread</ResponsiveDialogTitle>
          <ResponsiveDialogDescription>
            Launch a standalone T3 Code thread on a configured repository.
          </ResponsiveDialogDescription>
        </ResponsiveDialogHeader>

        <ResponsiveDialogBody className="space-y-4">
          <Field>
            <FieldLabel htmlFor="new-thread-repo">Repository</FieldLabel>
            <Select
              value={repo}
              items={repoItems}
              onValueChange={(val) => {
                if (val) {
                  setRepo(val)
                  setDryRunPreview(null)
                }
              }}
            >
              <SelectTrigger id="new-thread-repo" className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {repos.map((item) => (
                  <SelectItem key={item.repo} value={item.repo}>
                    {item.repo}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            {selectedRepoCfg && (
              <p className="text-[11px] text-muted-foreground">
                T3 project: <span className="font-mono">{selectedRepoCfg.t3_project}</span> · base{" "}
                <span className="font-mono">{selectedRepoCfg.base_ref ?? "origin/main"}</span>
              </p>
            )}
          </Field>

          <Field>
            <FieldLabel htmlFor="new-thread-title">Title</FieldLabel>
            <Input
              id="new-thread-title"
              value={title}
              onChange={(e) => {
                setTitle(e.target.value)
                setDryRunPreview(null)
              }}
              placeholder="Prepare release 1.18.0"
            />
          </Field>

          <Field>
            <FieldLabel htmlFor="new-thread-prompt">Prompt</FieldLabel>
            <div className="relative">
              <Textarea
                ref={textareaRef}
                id="new-thread-prompt"
                rows={4}
                value={prompt}
                onChange={(e) => {
                  setPrompt(e.target.value)
                  setCursor(e.target.selectionStart)
                  setMentionDismissed(false)
                  setActiveSkillIdx(0)
                  setDryRunPreview(null)
                }}
                onClick={(e) => {
                  setCursor(e.currentTarget.selectionStart)
                  setMentionDismissed(false)
                }}
                onKeyUp={(e) => {
                  if (
                    e.key !== "ArrowDown" &&
                    e.key !== "ArrowUp" &&
                    e.key !== "Enter" &&
                    e.key !== "Tab" &&
                    e.key !== "Escape"
                  ) {
                    setCursor(e.currentTarget.selectionStart)
                  }
                }}
                onKeyDown={(e) => {
                  if (filteredSkills.length === 0) return
                  if (e.key === "ArrowDown") {
                    e.preventDefault()
                    setActiveSkillIdx((idx) => (idx + 1) % filteredSkills.length)
                  } else if (e.key === "ArrowUp") {
                    e.preventDefault()
                    setActiveSkillIdx(
                      (idx) => (idx - 1 + filteredSkills.length) % filteredSkills.length,
                    )
                  } else if (e.key === "Enter" || e.key === "Tab") {
                    e.preventDefault()
                    insertSkill(filteredSkills[clampedSkillIdx])
                  } else if (e.key === "Escape") {
                    e.preventDefault()
                    setMentionDismissed(true)
                  }
                }}
                placeholder="Describe the task… Type $ to mention a T3 skill (e.g. $commit-release)"
                className="min-h-24"
              />

              {filteredSkills.length > 0 && (
                <div
                  role="listbox"
                  aria-label="T3 skills"
                  className="mt-1.5 max-h-44 overflow-y-auto rounded-lg border border-border bg-popover p-1 shadow-md"
                >
                  {filteredSkills.map((skill, idx) => (
                    <button
                      key={skill.name}
                      type="button"
                      role="option"
                      aria-selected={idx === clampedSkillIdx}
                      onMouseDown={(e) => {
                        e.preventDefault()
                        insertSkill(skill)
                      }}
                      className={`flex w-full items-baseline justify-between gap-2 rounded-md px-2 py-1.5 text-left text-xs transition-colors ${
                        idx === clampedSkillIdx
                          ? "bg-accent text-accent-foreground"
                          : "hover:bg-accent/60"
                      }`}
                    >
                      <span className="shrink-0 font-mono font-medium text-foreground">
                        ${skill.name}
                      </span>
                      {skill.description && (
                        <span className="truncate text-muted-foreground">{skill.description}</span>
                      )}
                    </button>
                  ))}
                </div>
              )}
            </div>
            {availableSkills.length > 0 && filteredSkills.length === 0 && (
              <p className="text-[11px] text-muted-foreground">
                Type <span className="font-mono">$</span> to autocomplete loaded T3 skills (
                {availableSkills.length} available).
              </p>
            )}
          </Field>

          <Field>
            <FieldLabel htmlFor="new-thread-tier">Tier</FieldLabel>
            <Select
              value={tier}
              items={threadTierItems}
              onValueChange={(val) => {
                if (val) {
                  setTier(val as CodeTier)
                  setDryRunPreview(null)
                }
              }}
            >
              <SelectTrigger id="new-thread-tier" className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="low">{threadTierItems.low}</SelectItem>
                <SelectItem value="high">{threadTierItems.high}</SelectItem>
              </SelectContent>
            </Select>
          </Field>

          <label className="flex cursor-pointer items-center gap-2 text-xs font-medium text-foreground">
            <input
              type="checkbox"
              checked={dryRun}
              onChange={(e) => {
                setDryRun(e.target.checked)
                setDryRunPreview(null)
              }}
              className="size-4 rounded border-border accent-primary"
            />
            <span>Dry run (preview assembled prompt without calling T3)</span>
          </label>

          {dryRunPreview && (
            <div className="space-y-1.5 rounded-lg border border-border bg-muted/30 p-3 text-xs">
              <div className="flex flex-wrap items-center gap-1.5 text-muted-foreground">
                <Badge variant="outline" className="font-mono text-[10px]">
                  dry-run
                </Badge>
                <span className="font-mono">{dryRunPreview.t3_project}</span>
                <span aria-hidden="true">·</span>
                <span className="font-mono">{dryRunPreview.base_ref}</span>
                <span aria-hidden="true">·</span>
                <span className="font-mono">{dryRunPreview.model}</span>
              </div>
              <pre className="max-h-36 overflow-auto rounded-md bg-background/70 p-2 font-mono text-[11px] whitespace-pre-wrap text-foreground">
                {dryRunPreview.prompt}
              </pre>
            </div>
          )}

          {errorMsg && (
            <Alert variant="destructive">
              <WarningCircleIcon className="size-4" />
              <AlertDescription>{errorMsg}</AlertDescription>
            </Alert>
          )}
        </ResponsiveDialogBody>

        <ResponsiveDialogFooter>
          <Button type="button" variant="outline" onClick={resetAndClose}>
            Cancel
          </Button>
          <Button type="button" disabled={!canSubmit} onClick={() => launchMutation.mutate()}>
            <RocketLaunchIcon className="size-4" />
            <span>
              {launchMutation.isPending
                ? dryRun
                  ? "Previewing..."
                  : "Launching..."
                : dryRun
                  ? "Preview dry-run"
                  : "Launch thread"}
            </span>
          </Button>
        </ResponsiveDialogFooter>
      </ResponsiveDialogContent>
    </ResponsiveDialog>
  )
}

export function CodePage() {
  const toast = useToast()
  const queryClient = useQueryClient()
  const authQuery = useAuthStatus()
  const profilesQuery = useProfiles()
  const activeProfileSlug = authQuery.data?.active_profile?.slug
  const codeEnabled = Boolean(authQuery.data?.code_enabled)
  const compatibleProfile = useMemo(
    () => pickCompatibleCodeProfile(authQuery.data, profilesQuery.data),
    [authQuery.data, profilesQuery.data],
  )
  const entryResolvedRef = useRef(false)
  const [autoSwitchingTo, setAutoSwitchingTo] = useState<string | null>(null)

  const [repoFilter, setRepoFilter] = useState<string>("__all__")
  const [showIgnored, setShowIgnored] = useState(false)
  const [selectedIssue, setSelectedIssue] = useState<EvaluatedIssue | null>(null)
  const [newThreadOpen, setNewThreadOpen] = useState(false)

  // Remember the most recently used Code-enabled profile for future auto-switches.
  useEffect(() => {
    if (codeEnabled && activeProfileSlug) {
      setLastCodeProfileSlug(activeProfileSlug)
    }
  }, [codeEnabled, activeProfileSlug])

  // Auto-switch once on entry when opening /code from a non-Code profile while another profile is compatible.
  useEffect(() => {
    if (entryResolvedRef.current) return
    if (authQuery.isLoading || authQuery.isFetching || !authQuery.data) return
    if (profilesQuery.isLoading) return
    entryResolvedRef.current = true
    if (codeEnabled) return
    if (compatibleProfile && compatibleProfile !== activeProfileSlug) {
      setAutoSwitchingTo(compatibleProfile)
      setActiveProfileSlug(compatibleProfile)
      void queryClient.invalidateQueries().finally(() => {
        setAutoSwitchingTo(null)
      })
    }
  }, [
    authQuery.data,
    authQuery.isLoading,
    authQuery.isFetching,
    profilesQuery.isLoading,
    codeEnabled,
    compatibleProfile,
    activeProfileSlug,
    queryClient,
  ])

  // Reset per-profile filter & modal selection when switching profiles while on /code.
  const prevProfileRef = useRef<string | undefined>(activeProfileSlug)
  useEffect(() => {
    if (
      prevProfileRef.current &&
      activeProfileSlug &&
      prevProfileRef.current !== activeProfileSlug
    ) {
      setRepoFilter("__all__")
      setSelectedIssue(null)
      setNewThreadOpen(false)
    }
    prevProfileRef.current = activeProfileSlug
  }, [activeProfileSlug])

  const configQuery = useQuery({
    queryKey: ["config", activeProfileSlug ?? "__active__"],
    queryFn: api.getConfig,
    enabled: codeEnabled,
  })

  const issuesQuery = useQuery({
    queryKey: ["code-issues", activeProfileSlug ?? "__active__"],
    queryFn: () => api.listCodeIssues(),
    enabled: codeEnabled,
  })

  const threadsQuery = useQuery({
    queryKey: ["code-threads", activeProfileSlug ?? "__active__", repoFilter],
    queryFn: () => api.listCodeThreads(repoFilter === "__all__" ? undefined : repoFilter),
    enabled: codeEnabled,
  })

  const runCycleMutation = useMutation({
    mutationFn: () => api.runCodeCycle(repoFilter === "__all__" ? undefined : { repo: repoFilter }),
    onSuccess: (report) => {
      queryClient.invalidateQueries({ queryKey: ["code-issues"] })
      const launched = report.launched
      toast.success(
        `Cycle complete: scanned ${report.scanned_repos} repo(s), launched ${launched.length} issue(s), ${report.remaining_eligible.length} remaining eligible.`,
        launched.length > 0
          ? {
              description: (
                <span className="flex flex-wrap gap-2">
                  {launched.map((item) => (
                    <span
                      key={`${item.repo}#${item.issue_number}`}
                      className="inline-flex items-center gap-1 rounded border border-border bg-muted/40 px-1.5 py-0.5 font-mono text-[11px]"
                    >
                      <span>
                        {item.repo}#{item.issue_number}
                      </span>
                      {item.thread_url && (
                        <a
                          href={item.thread_url}
                          target="_blank"
                          rel="noreferrer"
                          className="text-primary hover:underline"
                        >
                          <ArrowSquareOutIcon className="size-3" />
                        </a>
                      )}
                    </span>
                  ))}
                </span>
              ),
            }
          : undefined,
      )
    },
    onError: (err) => {
      toast.error(err instanceof ApiClientError ? err.message : "Failed to run code cycle")
    },
  })

  const issues = issuesQuery.data?.issues ?? []
  const configuredRepos = useMemo(
    () => configQuery.data?.profile.code?.repos ?? [],
    [configQuery.data],
  )
  const codeModels = configQuery.data?.profile.code?.models
  const uniqueRepos = useMemo(
    () =>
      Array.from(
        new Set([...configuredRepos.map((r) => r.repo), ...issues.map((i) => i.repo)]),
      ).sort(),
    [configuredRepos, issues],
  )
  const defaultNewThreadRepo = useMemo(() => {
    if (repoFilter !== "__all__" && configuredRepos.some((r) => r.repo === repoFilter)) {
      return repoFilter
    }
    return configuredRepos[0]?.repo ?? ""
  }, [repoFilter, configuredRepos])
  const repoItems = useMemo(
    () => ({
      __all__: "All repositories",
      ...Object.fromEntries(uniqueRepos.map((r) => [r, r])),
    }),
    [uniqueRepos],
  )

  const repoFilteredIssues = useMemo(
    () => (repoFilter === "__all__" ? issues : issues.filter((i) => i.repo === repoFilter)),
    [issues, repoFilter],
  )

  const activeIssues = useMemo(
    () => repoFilteredIssues.filter((i) => i.status !== "skipped" && i.status !== "blocked"),
    [repoFilteredIssues],
  )
  const activeCount = activeIssues.length
  const ignoredCount = repoFilteredIssues.length - activeCount

  const visibleIssues = useMemo(
    () => (showIgnored ? repoFilteredIssues : activeIssues),
    [repoFilteredIssues, activeIssues, showIgnored],
  )

  const groupedIssues = useMemo(() => {
    const groups = new Map<string, EvaluatedIssue[]>()
    for (const issue of visibleIssues) {
      const list = groups.get(issue.repo)
      if (list) list.push(issue)
      else groups.set(issue.repo, [issue])
    }
    return Array.from(groups.entries())
  }, [visibleIssues])

  const pendingAutoSwitch =
    Boolean(autoSwitchingTo) ||
    (!entryResolvedRef.current && !codeEnabled && Boolean(compatibleProfile))

  if (pendingAutoSwitch) {
    return (
      <div className="min-h-0 flex-1 overflow-y-auto p-4 pb-[max(1rem,env(safe-area-inset-bottom))] md:p-6">
        <div className="mx-auto max-w-4xl space-y-3">
          <Skeleton className="h-8 w-40" />
          <Skeleton className="h-24 w-full" />
        </div>
      </div>
    )
  }

  if (!authQuery.isLoading && !codeEnabled) {
    return (
      <div className="min-h-0 flex-1 overflow-y-auto p-4 pb-[max(1rem,env(safe-area-inset-bottom))] md:p-6">
        <div className="mx-auto max-w-4xl">
          <Card>
            <CardContent className="py-10">
              <Empty className="border-0">
                <EmptyHeader>
                  <EmptyMedia variant="icon">
                    <GitBranchIcon className="size-5" />
                  </EmptyMedia>
                  <EmptyTitle>Code orchestration is not configured</EmptyTitle>
                  <EmptyDescription>
                    Configure T3 Code and GitHub credentials in Integrations, and add at least one
                    repository in your profile&rsquo;s Code settings.
                  </EmptyDescription>
                </EmptyHeader>
                <EmptyContent>
                  <Button render={<Link to="/settings/$tab" params={{ tab: "integrations" }} />}>
                    Open Integrations settings
                  </Button>
                </EmptyContent>
              </Empty>
            </CardContent>
          </Card>
        </div>
      </div>
    )
  }

  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-4 pb-[max(1rem,env(safe-area-inset-bottom))] md:p-6">
      <div className="mx-auto max-w-4xl space-y-4">
        {/* Header */}
        <div className="space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="space-y-0.5">
              <h1 className="text-lg font-semibold tracking-tight md:text-xl">Code</h1>
              <p className="text-xs text-muted-foreground">
                {issuesQuery.data
                  ? `Last scanned ${formatTimestamp(issuesQuery.data.scanned_at)}`
                  : "GitHub issue orchestration via T3 Code"}
              </p>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              {(uniqueRepos.length > 1 || repoFilter !== "__all__") && (
                <Select
                  value={repoFilter}
                  items={repoItems}
                  onValueChange={(val) => val && setRepoFilter(val)}
                >
                  <SelectTrigger className="w-44 text-base md:text-xs">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="__all__">All repositories</SelectItem>
                    {uniqueRepos.map((repo) => (
                      <SelectItem key={repo} value={repo}>
                        {repo}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              )}

              <Button
                type="button"
                variant="outline"
                size="icon-sm"
                aria-label="Refresh"
                disabled={issuesQuery.isFetching || threadsQuery.isFetching}
                onClick={() => {
                  void issuesQuery.refetch()
                  void threadsQuery.refetch()
                }}
              >
                <ArrowClockwiseIcon
                  className={`size-4 ${
                    issuesQuery.isFetching || threadsQuery.isFetching ? "animate-spin" : ""
                  }`}
                />
              </Button>

              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={configuredRepos.length === 0}
                onClick={() => setNewThreadOpen(true)}
              >
                <PlusIcon className="size-4" />
                <span>New thread</span>
              </Button>

              <Button
                type="button"
                size="sm"
                disabled={runCycleMutation.isPending}
                onClick={() => runCycleMutation.mutate()}
              >
                <PlayIcon className="size-4" weight="fill" />
                <span>{runCycleMutation.isPending ? "Running..." : "Run auto"}</span>
              </Button>
            </div>
          </div>

          <div className="inline-flex items-center rounded-lg border border-border bg-muted/40 p-0.5">
            <button
              type="button"
              onClick={() => setShowIgnored(false)}
              className={`rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
                !showIgnored
                  ? "bg-background text-foreground shadow-xs"
                  : "text-muted-foreground hover:text-foreground"
              }`}
            >
              Active ({activeCount})
            </button>
            <button
              type="button"
              onClick={() => setShowIgnored(true)}
              className={`rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
                showIgnored
                  ? "bg-background text-foreground shadow-xs"
                  : "text-muted-foreground hover:text-foreground"
              }`}
            >
              All ({repoFilteredIssues.length})
            </button>
          </div>
        </div>

        {/* Errors Banners */}
        {issuesQuery.isError && (
          <Alert variant="destructive">
            <WarningCircleIcon className="size-4" />
            <AlertDescription>
              {issuesQuery.error instanceof ApiClientError
                ? issuesQuery.error.message
                : "Failed to scan repositories"}
            </AlertDescription>
          </Alert>
        )}

        {issuesQuery.data && issuesQuery.data.repo_errors.length > 0 && (
          <Alert variant="destructive">
            <WarningCircleIcon className="size-4" />
            <AlertDescription className="space-y-1 text-xs">
              {issuesQuery.data.repo_errors.map((err, i) => (
                <p key={i}>{err}</p>
              ))}
            </AlertDescription>
          </Alert>
        )}

        {/* Issue List */}
        {issuesQuery.isLoading ? (
          <div className="space-y-3">
            <Skeleton className="h-24 w-full rounded-xl" />
            <Skeleton className="h-24 w-full rounded-xl" />
            <Skeleton className="h-24 w-full rounded-xl" />
          </div>
        ) : visibleIssues.length === 0 ? (
          <Card>
            <CardContent className="py-10">
              <Empty className="border-0">
                <EmptyHeader>
                  <EmptyMedia variant="icon">
                    <GitBranchIcon className="size-5" />
                  </EmptyMedia>
                  <EmptyTitle>No issues to show</EmptyTitle>
                  <EmptyDescription>
                    {repoFilteredIssues.length > 0
                      ? "All scanned issues are currently skipped or blocked."
                      : "No open issues found across your configured repositories."}
                  </EmptyDescription>
                </EmptyHeader>
                {repoFilteredIssues.length > 0 && (
                  <EmptyContent>
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      onClick={() => setShowIgnored(true)}
                    >
                      Show ignored ({ignoredCount})
                    </Button>
                  </EmptyContent>
                )}
              </Empty>
            </CardContent>
          </Card>
        ) : (
          <div className="space-y-5">
            {groupedIssues.map(([repo, repoIssues]) => (
              <section key={repo} className="space-y-2">
                <div className="flex items-center gap-1.5 px-1 text-xs font-medium text-muted-foreground">
                  <GitBranchIcon className="size-3.5" />
                  <span className="font-mono text-foreground/80">{repo}</span>
                  <span className="text-muted-foreground/70">({repoIssues.length})</span>
                </div>
                <div className="divide-y divide-border overflow-hidden rounded-xl border border-border bg-card">
                  {repoIssues.map((issue) => (
                    <IssueRow
                      key={`${issue.repo}#${issue.number}`}
                      issue={issue}
                      onLaunch={(item) => setSelectedIssue(item)}
                    />
                  ))}
                </div>
              </section>
            ))}
          </div>
        )}

        {/* Launched free threads */}
        <section className="space-y-2 pt-2">
          <div className="flex items-center gap-1.5 px-1 text-xs font-medium text-muted-foreground">
            <TerminalWindowIcon className="size-3.5" />
            <span className="text-foreground/80">Launched threads</span>
            {threadsQuery.data && (
              <span className="text-muted-foreground/70">({threadsQuery.data.length})</span>
            )}
          </div>

          {threadsQuery.isLoading ? (
            <Skeleton className="h-20 w-full rounded-xl" />
          ) : threadsQuery.isError ? (
            <Alert variant="destructive">
              <WarningCircleIcon className="size-4" />
              <AlertDescription>
                {threadsQuery.error instanceof ApiClientError
                  ? threadsQuery.error.message
                  : "Failed to load launched threads"}
              </AlertDescription>
            </Alert>
          ) : (threadsQuery.data?.length ?? 0) === 0 ? (
            <div className="rounded-xl border border-border bg-card px-4 py-5 text-center text-xs text-muted-foreground">
              No standalone threads launched yet.
            </div>
          ) : (
            <div className="divide-y divide-border overflow-hidden rounded-xl border border-border bg-card">
              {(threadsQuery.data ?? []).map((thread) => (
                <ThreadRow key={thread.id} thread={thread} />
              ))}
            </div>
          )}
        </section>

        <LaunchIssueDialog
          key={selectedIssue ? `${selectedIssue.repo}#${selectedIssue.number}` : "none"}
          issue={selectedIssue}
          open={selectedIssue !== null}
          onOpenChange={(open) => {
            if (!open) setSelectedIssue(null)
          }}
          onLaunched={(outcome) => {
            toast.success(
              `Launched ${outcome.repo}#${outcome.issue_number} (${outcome.tier}, ${outcome.model})`,
              outcome.thread_url
                ? { action: { label: "Open thread", href: outcome.thread_url } }
                : undefined,
            )
          }}
        />

        <NewThreadDialog
          key={`${activeProfileSlug ?? "active"}-${defaultNewThreadRepo}-${newThreadOpen ? "open" : "closed"}`}
          open={newThreadOpen}
          onOpenChange={setNewThreadOpen}
          repos={configuredRepos}
          defaultRepo={defaultNewThreadRepo}
          models={codeModels}
          activeProfileSlug={activeProfileSlug}
          onLaunched={(outcome) => {
            toast.success(
              `Launched "${outcome.title}" on ${outcome.repo} (${outcome.tier}, ${outcome.model})`,
              outcome.thread_url
                ? { action: { label: "Open thread", href: outcome.thread_url } }
                : undefined,
            )
          }}
        />
      </div>
    </div>
  )
}
