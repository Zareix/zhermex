import { WarningCircleIcon } from "@phosphor-icons/react"
import { useForm } from "@tanstack/react-form"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { useState } from "react"

import { Alert, AlertDescription } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import {
  Field,
  FieldContent,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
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
import { Switch } from "@/components/ui/switch"
import { Textarea } from "@/components/ui/textarea"
import {
  ApiClientError,
  type CronKind,
  type CronNotifyPolicy,
  type CronPayload,
  type CronRecord,
  api,
} from "@/lib/api"

import { KIND_ITEMS, NOTIFY_ITEMS, SCHEDULE_PRESETS } from "./cron-shared"

interface CronFormValues {
  name: string
  enabled: boolean
  schedule: string
  timezone: string
  kind: CronKind
  prompt: string
  skills: string
  preflight: string
  modelOverride: string
  command: string
  cwd: string
  codeDryRun: boolean
  codeNoCleanup: boolean
  codeMaxPerRun: string
  notifyPolicy: CronNotifyPolicy
  notifierName: string
  notifyGroup: string
  hideFromSessions: boolean
}

function defaultTimezone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "Europe/Paris"
  } catch {
    return "Europe/Paris"
  }
}

function cronToFormValues(cron: CronRecord | null): CronFormValues {
  if (!cron) {
    return {
      name: "",
      enabled: true,
      schedule: "0 8 * * *",
      timezone: defaultTimezone(),
      kind: "prompt",
      prompt: "",
      skills: "",
      preflight: "",
      modelOverride: "",
      command: "",
      cwd: "",
      codeDryRun: false,
      codeNoCleanup: false,
      codeMaxPerRun: "",
      notifyPolicy: "on_error",
      notifierName: "__default__",
      notifyGroup: "",
      hideFromSessions: false,
    }
  }
  return {
    name: cron.name,
    enabled: cron.enabled,
    schedule: cron.schedule,
    timezone: cron.timezone,
    kind: cron.kind,
    prompt: cron.payload.kind === "prompt" ? cron.payload.prompt : "",
    skills: cron.payload.kind === "prompt" ? cron.payload.skills.join(", ") : "",
    preflight: cron.payload.kind === "prompt" ? (cron.payload.preflight ?? "") : "",
    modelOverride: cron.payload.kind === "prompt" ? (cron.payload.model_override ?? "") : "",
    command: cron.payload.kind === "script" ? cron.payload.command : "",
    cwd: cron.payload.kind === "script" ? (cron.payload.cwd ?? "") : "",
    codeDryRun: cron.payload.kind === "code" ? Boolean(cron.payload.dry_run) : false,
    codeNoCleanup: cron.payload.kind === "code" ? Boolean(cron.payload.no_cleanup) : false,
    codeMaxPerRun:
      cron.payload.kind === "code" && cron.payload.max_per_run != null
        ? String(cron.payload.max_per_run)
        : "",
    notifyPolicy: cron.notify_policy,
    notifierName: cron.notifier_name ?? "__default__",
    notifyGroup: cron.notify_group ?? "",
    hideFromSessions: cron.hide_from_sessions,
  }
}

function formValuesToPayload(v: CronFormValues): CronPayload {
  if (v.kind === "script") {
    return {
      kind: "script",
      command: v.command.trim(),
      cwd: v.cwd.trim() || null,
    }
  }
  if (v.kind === "code") {
    const maxPerRun = v.codeMaxPerRun.trim() === "" ? null : Number(v.codeMaxPerRun)
    return {
      kind: "code",
      dry_run: v.codeDryRun,
      no_cleanup: v.codeNoCleanup,
      max_per_run: maxPerRun !== null && !Number.isNaN(maxPerRun) ? maxPerRun : null,
    }
  }
  return {
    kind: "prompt",
    prompt: v.prompt.trim(),
    skills: v.skills
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean),
    preflight: v.preflight.trim() || null,
    model_override: v.modelOverride.trim() || null,
  }
}

export function CronFormDialog({
  open,
  onOpenChange,
  formSession,
  editing,
  notifiers,
  onSaved,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  formSession: number
  editing: CronRecord | null
  notifiers: string[]
  onSaved: (msg: string) => void
}) {
  return (
    <ResponsiveDialog open={open} onOpenChange={onOpenChange}>
      <ResponsiveDialogContent className="sm:max-w-xl">
        <ResponsiveDialogHeader>
          <ResponsiveDialogTitle>{editing ? "Edit Cron" : "New Cron"}</ResponsiveDialogTitle>
          <ResponsiveDialogDescription>
            Schedule an autonomous agent prompt (with optional zero-token preflight), a direct shell
            script, or a native Code issue-orchestration cycle.
          </ResponsiveDialogDescription>
        </ResponsiveDialogHeader>

        <CronFormBody
          key={formSession}
          editing={editing}
          notifiers={notifiers}
          onClose={() => onOpenChange(false)}
          onSaved={onSaved}
        />
      </ResponsiveDialogContent>
    </ResponsiveDialog>
  )
}

function CronFormBody({
  editing,
  notifiers,
  onClose,
  onSaved,
}: {
  editing: CronRecord | null
  notifiers: string[]
  onClose: () => void
  onSaved: (msg: string) => void
}) {
  const queryClient = useQueryClient()
  const [formError, setFormError] = useState<string | null>(null)

  const notifierItems: Record<string, string> = {
    __default__: "Profile default",
    ...Object.fromEntries(notifiers.map((n) => [n, n])),
  }

  const saveMutation = useMutation({
    mutationFn: async (v: CronFormValues) => {
      const payload = formValuesToPayload(v)
      const notifierName = v.notifierName === "__default__" ? "" : v.notifierName
      const notifyGroup = v.notifyGroup.trim() || null
      if (editing) {
        return api.updateCron(editing.id, {
          name: v.name.trim(),
          enabled: v.enabled,
          schedule: v.schedule.trim(),
          timezone: v.timezone.trim() || "UTC",
          payload,
          notify_policy: v.notifyPolicy,
          notifier_name: notifierName || null,
          notify_group: notifyGroup,
          hide_from_sessions: v.hideFromSessions,
        })
      }
      return api.createCron({
        name: v.name.trim(),
        enabled: v.enabled,
        schedule: v.schedule.trim(),
        timezone: v.timezone.trim() || "UTC",
        payload,
        notify_policy: v.notifyPolicy,
        notifier_name: notifierName || null,
        notify_group: notifyGroup,
        hide_from_sessions: v.hideFromSessions,
      })
    },
    onSuccess: (cron) => {
      setFormError(null)
      queryClient.invalidateQueries({ queryKey: ["crons"] })
      if (editing) {
        queryClient.invalidateQueries({ queryKey: ["cron", editing.id] })
      }
      onClose()
      onSaved(editing ? `Updated cron '${cron.name}'.` : `Created cron '${cron.name}'.`)
    },
    onError: (err) => {
      setFormError(err instanceof ApiClientError ? err.message : "Failed to save cron")
    },
  })

  const form = useForm({
    defaultValues: cronToFormValues(editing),
    onSubmit: async ({ value }) => {
      if (value.kind === "code" && value.codeMaxPerRun.trim() !== "") {
        const parsed = Number(value.codeMaxPerRun.trim())
        if (!Number.isInteger(parsed) || parsed <= 0) {
          setFormError("Max issues per run must be a positive integer.")
          return
        }
      }
      setFormError(null)
      await saveMutation.mutateAsync(value)
    },
  })

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault()
        e.stopPropagation()
        void form.handleSubmit()
      }}
      className="flex min-h-0 flex-1 flex-col md:gap-4"
    >
      <ResponsiveDialogBody className="space-y-4">
        {formError && (
          <Alert variant="destructive">
            <WarningCircleIcon className="size-4" />
            <AlertDescription>{formError}</AlertDescription>
          </Alert>
        )}

        <FieldGroup>
          <div className="grid gap-4 sm:grid-cols-2">
            <form.Field name="name">
              {(field) => (
                <Field>
                  <FieldLabel htmlFor="cron-name">Name</FieldLabel>
                  <Input
                    id="cron-name"
                    required
                    value={field.state.value}
                    onChange={(e) => field.handleChange(e.target.value)}
                    placeholder="Morning digest"
                  />
                </Field>
              )}
            </form.Field>

            <form.Field name="kind">
              {(field) => (
                <Field>
                  <FieldLabel htmlFor="cron-kind">Type</FieldLabel>
                  <Select
                    value={field.state.value}
                    items={KIND_ITEMS}
                    onValueChange={(val) => val && field.handleChange(val as CronKind)}
                  >
                    <SelectTrigger id="cron-kind" className="w-full">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="prompt">Prompt (Agent run)</SelectItem>
                      <SelectItem value="script">Script (Shell · 0 tokens)</SelectItem>
                      <SelectItem value="code">Code (Issues · 0 tokens)</SelectItem>
                    </SelectContent>
                  </Select>
                </Field>
              )}
            </form.Field>
          </div>

          <div className="grid gap-4 sm:grid-cols-2">
            <form.Field name="schedule">
              {(field) => (
                <Field>
                  <FieldLabel htmlFor="cron-schedule">Cron schedule</FieldLabel>
                  <Input
                    id="cron-schedule"
                    required
                    value={field.state.value}
                    onChange={(e) => field.handleChange(e.target.value)}
                    placeholder="0 8 * * *"
                    className="font-mono"
                  />
                  <div className="mt-1 flex flex-wrap gap-1">
                    {SCHEDULE_PRESETS.map((preset) => (
                      <button
                        key={preset.value}
                        type="button"
                        onClick={() => field.handleChange(preset.value)}
                        className="rounded border border-border bg-muted/40 px-1.5 py-0.5 text-[10px] text-muted-foreground hover:bg-muted hover:text-foreground"
                      >
                        {preset.label}
                      </button>
                    ))}
                  </div>
                </Field>
              )}
            </form.Field>

            <form.Field name="timezone">
              {(field) => (
                <Field>
                  <FieldLabel htmlFor="cron-tz">Timezone (IANA)</FieldLabel>
                  <Input
                    id="cron-tz"
                    value={field.state.value}
                    onChange={(e) => field.handleChange(e.target.value)}
                    placeholder="Europe/Paris"
                    className="font-mono"
                  />
                </Field>
              )}
            </form.Field>
          </div>

          <form.Subscribe selector={(s) => s.values.kind}>
            {(kind) =>
              kind === "prompt" ? (
                <>
                  <form.Field name="prompt">
                    {(field) => (
                      <Field>
                        <FieldLabel htmlFor="cron-prompt">Prompt</FieldLabel>
                        <Textarea
                          id="cron-prompt"
                          required
                          rows={4}
                          value={field.state.value}
                          onChange={(e) => field.handleChange(e.target.value)}
                          placeholder="Check RSS feeds / pending PRs and summarize what needs attention..."
                          className="text-base md:text-sm"
                        />
                      </Field>
                    )}
                  </form.Field>

                  <form.Field name="preflight">
                    {(field) => (
                      <Field>
                        <FieldLabel htmlFor="cron-preflight">
                          Preflight command (optional)
                        </FieldLabel>
                        <Input
                          id="cron-preflight"
                          value={field.state.value}
                          onChange={(e) => field.handleChange(e.target.value)}
                          placeholder="test -s /tmp/alerts.log && cat /tmp/alerts.log"
                          className="font-mono"
                        />
                        <FieldDescription>
                          Runs before calling the LLM. A non-zero exit skips the run (0 tokens);
                          stdout is injected into the prompt.
                        </FieldDescription>
                      </Field>
                    )}
                  </form.Field>

                  <div className="grid gap-4 sm:grid-cols-2">
                    <form.Field name="skills">
                      {(field) => (
                        <Field>
                          <FieldLabel htmlFor="cron-skills">
                            Pre-loaded skills (comma-separated)
                          </FieldLabel>
                          <Input
                            id="cron-skills"
                            value={field.state.value}
                            onChange={(e) => field.handleChange(e.target.value)}
                            placeholder="morning-brief, monitoring"
                            className="font-mono"
                          />
                        </Field>
                      )}
                    </form.Field>
                    <form.Field name="modelOverride">
                      {(field) => (
                        <Field>
                          <FieldLabel htmlFor="cron-model">Model override (optional)</FieldLabel>
                          <Input
                            id="cron-model"
                            value={field.state.value}
                            onChange={(e) => field.handleChange(e.target.value)}
                            placeholder="Uses profile default"
                            className="font-mono"
                          />
                        </Field>
                      )}
                    </form.Field>
                  </div>
                </>
              ) : kind === "code" ? (
                <>
                  <form.Field name="codeMaxPerRun">
                    {(field) => (
                      <Field>
                        <FieldLabel htmlFor="cron-code-max">
                          Max issues per run (optional override)
                        </FieldLabel>
                        <Input
                          id="cron-code-max"
                          type="number"
                          min={1}
                          value={field.state.value}
                          onChange={(e) => field.handleChange(e.target.value)}
                          placeholder="Uses profile code.max_per_run"
                          className="font-mono text-base md:text-sm"
                        />
                      </Field>
                    )}
                  </form.Field>
                  <form.Field name="codeDryRun">
                    {(field) => (
                      <Field orientation="horizontal" className="justify-between">
                        <FieldContent>
                          <FieldLabel htmlFor="cron-code-dry-run">Dry run</FieldLabel>
                          <FieldDescription>
                            Scan and evaluate issues without launching T3 Code threads.
                          </FieldDescription>
                        </FieldContent>
                        <Switch
                          id="cron-code-dry-run"
                          checked={field.state.value}
                          onCheckedChange={(checked) => field.handleChange(checked)}
                        />
                      </Field>
                    )}
                  </form.Field>
                  <form.Field name="codeNoCleanup">
                    {(field) => (
                      <Field orientation="horizontal" className="justify-between">
                        <FieldContent>
                          <FieldLabel htmlFor="cron-code-no-cleanup">
                            Skip branch cleanup
                          </FieldLabel>
                          <FieldDescription>
                            Do not run remote branch cleanup after launching issues.
                          </FieldDescription>
                        </FieldContent>
                        <Switch
                          id="cron-code-no-cleanup"
                          checked={field.state.value}
                          onCheckedChange={(checked) => field.handleChange(checked)}
                        />
                      </Field>
                    )}
                  </form.Field>
                </>
              ) : (
                <>
                  <form.Field name="command">
                    {(field) => (
                      <Field>
                        <FieldLabel htmlFor="cron-cmd">Shell command (0 LLM tokens)</FieldLabel>
                        <Textarea
                          id="cron-cmd"
                          required
                          rows={4}
                          value={field.state.value}
                          onChange={(e) => field.handleChange(e.target.value)}
                          placeholder="uv run python scripts/check_disk.py"
                          className="font-mono text-base md:text-xs"
                        />
                      </Field>
                    )}
                  </form.Field>
                  <form.Field name="cwd">
                    {(field) => (
                      <Field>
                        <FieldLabel htmlFor="cron-cwd">Working directory (optional)</FieldLabel>
                        <Input
                          id="cron-cwd"
                          value={field.state.value}
                          onChange={(e) => field.handleChange(e.target.value)}
                          placeholder="Defaults to profile workspace/"
                          className="font-mono"
                        />
                      </Field>
                    )}
                  </form.Field>
                </>
              )
            }
          </form.Subscribe>

          <div className="grid gap-4 sm:grid-cols-2">
            <form.Field name="notifyPolicy">
              {(field) => (
                <Field>
                  <FieldLabel htmlFor="cron-notify">Notification policy</FieldLabel>
                  <Select
                    value={field.state.value}
                    items={NOTIFY_ITEMS}
                    onValueChange={(val) => val && field.handleChange(val as CronNotifyPolicy)}
                  >
                    <SelectTrigger id="cron-notify" className="w-full">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="never">Never</SelectItem>
                      <SelectItem value="on_error">On error only</SelectItem>
                      <SelectItem value="on_output">On non-empty output or error</SelectItem>
                      <SelectItem value="always">Always</SelectItem>
                    </SelectContent>
                  </Select>
                </Field>
              )}
            </form.Field>

            <form.Field name="notifierName">
              {(field) => (
                <Field>
                  <FieldLabel htmlFor="cron-notifier">Notifier</FieldLabel>
                  <Select
                    value={field.state.value}
                    items={notifierItems}
                    onValueChange={(val) => val && field.handleChange(val)}
                  >
                    <SelectTrigger id="cron-notifier" className="w-full">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="__default__">Profile default</SelectItem>
                      {notifiers.map((n) => (
                        <SelectItem key={n} value={n}>
                          {n}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </Field>
              )}
            </form.Field>
          </div>

          <form.Field name="notifyGroup">
            {(field) => (
              <Field>
                <FieldLabel htmlFor="cron-notify-group">Notification group (optional)</FieldLabel>
                <Input
                  id="cron-notify-group"
                  value={field.state.value}
                  onChange={(e) => field.handleChange(e.target.value)}
                  placeholder="Zhermex Crons"
                  maxLength={80}
                />
                <FieldDescription>
                  Push notification group (e.g. Bark) to sort or mute this cron independently.
                  Defaults to &ldquo;Zhermex Crons&rdquo;.
                </FieldDescription>
              </Field>
            )}
          </form.Field>

          <form.Field name="enabled">
            {(field) => (
              <Field orientation="horizontal" className="justify-between">
                <FieldContent>
                  <FieldLabel htmlFor="cron-enabled">Enabled</FieldLabel>
                  <FieldDescription>
                    Paused crons stay saved and can still be triggered manually.
                  </FieldDescription>
                </FieldContent>
                <Switch
                  id="cron-enabled"
                  checked={field.state.value}
                  onCheckedChange={(checked) => field.handleChange(checked)}
                />
              </Field>
            )}
          </form.Field>

          <form.Field name="hideFromSessions">
            {(field) => (
              <Field orientation="horizontal" className="justify-between">
                <FieldContent>
                  <FieldLabel htmlFor="cron-hide-from-sessions">Hide from sessions</FieldLabel>
                  <FieldDescription>
                    Keep this cron&rsquo;s output sessions out of the sessions history and search.
                  </FieldDescription>
                </FieldContent>
                <Switch
                  id="cron-hide-from-sessions"
                  checked={field.state.value}
                  onCheckedChange={(checked) => field.handleChange(checked)}
                />
              </Field>
            )}
          </form.Field>
        </FieldGroup>
      </ResponsiveDialogBody>

      <ResponsiveDialogFooter>
        <Button type="button" variant="outline" onClick={onClose}>
          Cancel
        </Button>
        <Button type="submit" disabled={saveMutation.isPending}>
          {saveMutation.isPending ? "Saving..." : editing ? "Save changes" : "Create cron"}
        </Button>
      </ResponsiveDialogFooter>
    </form>
  )
}
