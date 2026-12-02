import {
  ArrowSquareOutIcon,
  CaretDownIcon,
  CheckIcon,
  ClockIcon,
  PencilSimpleIcon,
  PlayIcon,
  PlusIcon,
  SparkleIcon,
  TerminalIcon,
  TrashIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react";
import { useForm } from "@tanstack/react-form";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { HighlightedCodeBlock } from "@/components/MarkdownMessage";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import {
  ResponsiveDialog,
  ResponsiveDialogBody,
  ResponsiveDialogContent,
  ResponsiveDialogDescription,
  ResponsiveDialogFooter,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
} from "@/components/ui/responsive-dialog";
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty";
import {
  Field,
  FieldContent,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import {
  ApiClientError,
  type CronKind,
  type CronNotifyPolicy,
  type CronPayload,
  type CronRecord,
  api,
} from "@/lib/api";

const SCHEDULE_PRESETS = [
  { label: "Every 15 min", value: "*/15 * * * *" },
  { label: "Hourly", value: "0 * * * *" },
  { label: "Daily 08:00", value: "0 8 * * *" },
  { label: "Weekdays 09:00", value: "0 9 * * 1-5" },
];

const KIND_ITEMS: Record<CronKind, string> = {
  prompt: "Prompt (Agent run)",
  script: "Script (Shell · 0 tokens)",
};

const NOTIFY_ITEMS: Record<CronNotifyPolicy, string> = {
  never: "Never",
  on_error: "On error only",
  on_output: "On non-empty output or error",
  always: "Always",
};

interface CronFormValues {
  name: string;
  enabled: boolean;
  schedule: string;
  timezone: string;
  kind: CronKind;
  prompt: string;
  skills: string;
  preflight: string;
  modelOverride: string;
  command: string;
  cwd: string;
  notifyPolicy: CronNotifyPolicy;
  notifierName: string;
}

function defaultTimezone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "Europe/Paris";
  } catch {
    return "Europe/Paris";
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
      notifyPolicy: "on_error",
      notifierName: "__default__",
    };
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
    notifyPolicy: cron.notify_policy,
    notifierName: cron.notifier_name ?? "__default__",
  };
}

function formValuesToPayload(v: CronFormValues): CronPayload {
  if (v.kind === "script") {
    return {
      kind: "script",
      command: v.command.trim(),
      cwd: v.cwd.trim() || null,
    };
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
  };
}

function formatIso(iso: string | null): string {
  if (!iso) return "—";
  try {
    return new Date(iso).toLocaleString(undefined, {
      month: "short",
      day: "numeric",
      hour: "2-digit",
      minute: "2-digit",
    });
  } catch {
    return iso;
  }
}

function statusVariant(status: string | null): "default" | "secondary" | "destructive" | "outline" {
  if (status === "failed") return "destructive";
  if (status === "running") return "default";
  if (status === "skipped") return "outline";
  return "secondary";
}

function CronFormDialog({
  open,
  onOpenChange,
  formSession,
  editing,
  notifiers,
  onSaved,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  formSession: number;
  editing: CronRecord | null;
  notifiers: string[];
  onSaved: (msg: string) => void;
}) {
  return (
    <ResponsiveDialog open={open} onOpenChange={onOpenChange}>
      <ResponsiveDialogContent className="sm:max-w-xl">
        <ResponsiveDialogHeader>
          <ResponsiveDialogTitle>{editing ? "Edit Cron" : "New Cron"}</ResponsiveDialogTitle>
          <ResponsiveDialogDescription>
            Schedule an autonomous agent prompt (with optional zero-token preflight) or a direct
            shell script.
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
  );
}

function CronFormBody({
  editing,
  notifiers,
  onClose,
  onSaved,
}: {
  editing: CronRecord | null;
  notifiers: string[];
  onClose: () => void;
  onSaved: (msg: string) => void;
}) {
  const queryClient = useQueryClient();
  const [formError, setFormError] = useState<string | null>(null);

  const notifierItems: Record<string, string> = {
    __default__: "Profile default",
    ...Object.fromEntries(notifiers.map((n) => [n, n])),
  };

  const saveMutation = useMutation({
    mutationFn: async (v: CronFormValues) => {
      const payload = formValuesToPayload(v);
      const notifierName = v.notifierName === "__default__" ? "" : v.notifierName;
      if (editing) {
        return api.updateCron(editing.id, {
          name: v.name.trim(),
          enabled: v.enabled,
          schedule: v.schedule.trim(),
          timezone: v.timezone.trim() || "UTC",
          payload,
          notify_policy: v.notifyPolicy,
          notifier_name: notifierName,
        });
      }
      return api.createCron({
        name: v.name.trim(),
        enabled: v.enabled,
        schedule: v.schedule.trim(),
        timezone: v.timezone.trim() || "UTC",
        payload,
        notify_policy: v.notifyPolicy,
        notifier_name: notifierName || null,
      });
    },
    onSuccess: (cron) => {
      setFormError(null);
      queryClient.invalidateQueries({ queryKey: ["crons"] });
      if (editing) {
        queryClient.invalidateQueries({ queryKey: ["cron", editing.id] });
      }
      onClose();
      onSaved(editing ? `Updated cron '${cron.name}'.` : `Created cron '${cron.name}'.`);
    },
    onError: (err) => {
      setFormError(err instanceof ApiClientError ? err.message : "Failed to save cron");
    },
  });

  const form = useForm({
    defaultValues: cronToFormValues(editing),
    onSubmit: async ({ value }) => {
      setFormError(null);
      await saveMutation.mutateAsync(value);
    },
  });

  return (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            e.stopPropagation();
            void form.handleSubmit();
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
  );
}

function CronCard({
  cron,
  onEdit,
  onFlash,
  onError,
}: {
  cron: CronRecord;
  onEdit: () => void;
  onFlash: (msg: string) => void;
  onError: (msg: string) => void;
}) {
  const queryClient = useQueryClient();
  const [logsOpen, setLogsOpen] = useState(false);

  const detailQuery = useQuery({
    queryKey: ["cron", cron.id],
    queryFn: () => api.getCron(cron.id),
    enabled: logsOpen,
    refetchInterval: logsOpen ? 3000 : false,
  });

  const toggleMutation = useMutation({
    mutationFn: (enabled: boolean) => api.updateCron(cron.id, { enabled }),
    onSuccess: (updated) => {
      queryClient.invalidateQueries({ queryKey: ["crons"] });
      onFlash(updated.enabled ? `Resumed '${updated.name}'.` : `Paused '${updated.name}'.`);
    },
    onError: (err) => {
      onError(err instanceof ApiClientError ? err.message : "Failed to update cron");
    },
  });

  const runMutation = useMutation({
    mutationFn: () => api.runCronNow(cron.id),
    onSuccess: () => {
      setLogsOpen(true);
      queryClient.invalidateQueries({ queryKey: ["crons"] });
      queryClient.invalidateQueries({ queryKey: ["cron", cron.id] });
      onFlash(`Triggered '${cron.name}' now.`);
    },
    onError: (err) => {
      onError(err instanceof ApiClientError ? err.message : "Failed to trigger cron");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: () => api.deleteCron(cron.id),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["crons"] });
      onFlash(`Deleted '${cron.name}'.`);
    },
    onError: (err) => {
      onError(err instanceof ApiClientError ? err.message : "Failed to delete cron");
    },
  });

  const runs = detailQuery.data?.runs ?? [];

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
              <span>Next: {formatIso(cron.next_run_at)}</span>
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
              onClick={() => deleteMutation.mutate()}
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
              </div>
            </div>
          ) : (
            <div className="space-y-1">
              <p className="truncate font-mono text-foreground">{cron.payload.command}</p>
              <div className="flex flex-wrap items-center gap-2 text-[11px] text-muted-foreground">
                <span>0 tokens</span>
                {cron.payload.cwd && <span className="font-mono">cwd: {cron.payload.cwd}</span>}
                <span>notify: {NOTIFY_ITEMS[cron.notify_policy]}</span>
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
  );
}

export function CronsPage() {
  const [dialogOpen, setDialogOpen] = useState(false);
  const [formSession, setFormSession] = useState(0);
  const [editing, setEditing] = useState<CronRecord | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const cronsQuery = useQuery({
    queryKey: ["crons"],
    queryFn: api.listCrons,
    refetchInterval: 10_000,
  });

  const configQuery = useQuery({
    queryKey: ["config"],
    queryFn: api.getConfig,
    staleTime: 60_000,
  });

  const flashSuccess = (msg: string) => {
    setErrorMsg(null);
    setStatusMsg(msg);
    setTimeout(() => setStatusMsg(null), 3500);
  };

  const crons = cronsQuery.data ?? [];
  const notifiers = configQuery.data?.notifiers ?? [];

  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-4 pb-[max(1rem,env(safe-area-inset-bottom))] md:p-6">
      <div className="mx-auto max-w-4xl space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h1 className="text-lg font-semibold tracking-tight md:text-xl">Crons</h1>
            <p className="text-xs text-muted-foreground">
              Scheduled agent prompts (with zero-token preflight checks) and direct shell scripts.
            </p>
          </div>
          <Button
            size="sm"
            onClick={() => {
              setEditing(null);
              setFormSession((n) => n + 1);
              setDialogOpen(true);
            }}
          >
            <PlusIcon className="size-4" />
            <span>New cron</span>
          </Button>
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

        {cronsQuery.isLoading ? (
          <div className="space-y-3">
            <Skeleton className="h-32 w-full rounded-xl" />
            <Skeleton className="h-32 w-full rounded-xl" />
          </div>
        ) : crons.length === 0 ? (
          <Card>
            <CardContent className="py-10">
              <Empty className="border-0">
                <EmptyHeader>
                  <EmptyMedia variant="icon">
                    <ClockIcon className="size-5" />
                  </EmptyMedia>
                  <EmptyTitle>No scheduled crons yet</EmptyTitle>
                  <EmptyDescription>
                    Create a prompt job with preflight gating or a zero-token shell script.
                  </EmptyDescription>
                </EmptyHeader>
              </Empty>
            </CardContent>
          </Card>
        ) : (
          <div className="space-y-3">
            {crons.map((cron) => (
              <CronCard
                key={cron.id}
                cron={cron}
                onEdit={() => {
                  setEditing(cron);
                  setFormSession((n) => n + 1);
                  setDialogOpen(true);
                }}
                onFlash={flashSuccess}
                onError={(msg) => {
                  setStatusMsg(null);
                  setErrorMsg(msg);
                }}
              />
            ))}
          </div>
        )}

        <CronFormDialog
          open={dialogOpen}
          onOpenChange={setDialogOpen}
          formSession={formSession}
          editing={editing}
          notifiers={notifiers}
          onSaved={flashSuccess}
        />
      </div>
    </div>
  );
}
