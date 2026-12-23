import { PlusIcon, TrashIcon, WarningCircleIcon } from "@phosphor-icons/react"
import { useForm } from "@tanstack/react-form"
import { useState } from "react"

import { SettingsSaveBar } from "@/components/settings/SettingsSaveBar"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Field, FieldDescription, FieldGroup, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import {
  type CodeCleanupMode,
  type CodeProfileConfig,
  type ConfigResponse,
  type ProfileConfig,
} from "@/lib/api"

const CLEANUP_MODE_ITEMS: Record<CodeCleanupMode, string> = {
  off: "Off",
  dry_run: "Dry run (report only)",
  apply: "Apply (delete remote branches)",
}

interface RepoRow {
  repo: string
  t3_project: string
  base_ref: string
}

interface CodeFormValues {
  repos: RepoRow[]
  maxPerRun: string
  retryAfterDays: string
  skipLabels: string
  tierHighLabel: string
  tierLowLabel: string
  modelHigh: string
  modelLow: string
  cleanupMode: CodeCleanupMode
  orphanAfterDays: string
}

function profileToCodeForm(p: ProfileConfig): CodeFormValues {
  const c = p.code
  return {
    repos: (c?.repos ?? []).map((r) => ({
      repo: r.repo,
      t3_project: r.t3_project,
      base_ref: r.base_ref ?? "",
    })),
    maxPerRun: String(c?.max_per_run ?? 2),
    retryAfterDays: String(c?.retry_after_days ?? 7),
    skipLabels: (c?.skip_labels ?? []).join(", "),
    tierHighLabel: c?.tier_high_label ?? "tier:high",
    tierLowLabel: c?.tier_low_label ?? "tier:low",
    modelHigh: c?.models.high ?? "",
    modelLow: c?.models.low ?? "",
    cleanupMode: c?.cleanup.mode ?? "dry_run",
    orphanAfterDays: String(c?.cleanup.orphan_after_days ?? 7),
  }
}

function validateCodeForm(v: CodeFormValues): string | null {
  for (let i = 0; i < v.repos.length; i++) {
    const row = v.repos[i]
    const hasRepo = row.repo.trim().length > 0
    const hasProject = row.t3_project.trim().length > 0
    const hasBaseRef = row.base_ref.trim().length > 0
    if ((hasRepo || hasProject || hasBaseRef) && (!hasRepo || !hasProject)) {
      return `Repository row #${i + 1} must include both GitHub repo and T3 project.`
    }
  }

  const maxPerRun = Number(v.maxPerRun.trim())
  if (!v.maxPerRun.trim() || !Number.isInteger(maxPerRun) || maxPerRun < 1) {
    return "Max issues per run must be an integer of at least 1."
  }

  const retryAfterDays = Number(v.retryAfterDays.trim())
  if (!v.retryAfterDays.trim() || !Number.isInteger(retryAfterDays) || retryAfterDays < 0) {
    return "Retry cooldown (days) must be a non-negative integer."
  }

  if (!v.modelHigh.trim()) {
    return "High tier model is required."
  }
  if (!v.modelLow.trim()) {
    return "Low tier model is required."
  }

  const orphanAfterDays = Number(v.orphanAfterDays.trim())
  if (!v.orphanAfterDays.trim() || !Number.isInteger(orphanAfterDays) || orphanAfterDays < 0) {
    return "Orphan branch age (days) must be a non-negative integer."
  }

  return null
}

function codeFormToConfig(v: CodeFormValues): CodeProfileConfig {
  const maxPerRun = Number(v.maxPerRun.trim())
  const retryAfterDays = Number(v.retryAfterDays.trim())
  const orphanAfterDays = Number(v.orphanAfterDays.trim())

  return {
    repos: v.repos
      .filter((r) => r.repo.trim() && r.t3_project.trim())
      .map((r) => ({
        repo: r.repo.trim(),
        t3_project: r.t3_project.trim(),
        base_ref: r.base_ref.trim() || null,
      })),
    max_per_run: maxPerRun,
    retry_after_days: retryAfterDays,
    skip_labels: v.skipLabels
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean),
    tier_high_label: v.tierHighLabel.trim() || "tier:high",
    tier_low_label: v.tierLowLabel.trim() || "tier:low",
    models: {
      high: v.modelHigh.trim(),
      low: v.modelLow.trim(),
    },
    cleanup: {
      mode: v.cleanupMode,
      orphan_after_days: orphanAfterDays,
    },
  }
}

export function CodeSettingsSection({
  data,
  onSave,
  isSaving,
}: {
  data: ConfigResponse
  onSave: (profile: ProfileConfig) => Promise<void>
  isSaving: boolean
}) {
  const [errorMsg, setErrorMsg] = useState<string | null>(null)

  const form = useForm({
    defaultValues: profileToCodeForm(data.profile),
    onSubmit: async ({ value }) => {
      const validationError = validateCodeForm(value)
      if (validationError) {
        setErrorMsg(validationError)
        return
      }
      setErrorMsg(null)
      await onSave({
        ...data.profile,
        code: codeFormToConfig(value),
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
      {errorMsg && (
        <Alert variant="destructive">
          <WarningCircleIcon className="size-4" />
          <AlertDescription>{errorMsg}</AlertDescription>
        </Alert>
      )}
      {/* Repositories */}
      <Card>
        <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-2">
          <div>
            <CardTitle className="text-base">Tracked Repositories</CardTitle>
            <CardDescription>
              Map GitHub repositories (<code>owner/name</code>) to T3 Code projects.
            </CardDescription>
          </div>
          <form.Field name="repos" mode="array">
            {(field) => (
              <Button
                type="button"
                variant="outline"
                size="xs"
                onClick={() =>
                  field.pushValue({
                    repo: "",
                    t3_project: "",
                    base_ref: "",
                  })
                }
              >
                <PlusIcon className="size-3.5" />
                <span>Add repo</span>
              </Button>
            )}
          </form.Field>
        </CardHeader>
        <CardContent>
          <form.Field name="repos" mode="array">
            {(field) =>
              field.state.value.length === 0 ? (
                <p className="text-xs text-muted-foreground">
                  No repositories configured. Add a repository to enable Code orchestration for this
                  profile.
                </p>
              ) : (
                <div className="space-y-3">
                  {field.state.value.map((_, idx) => (
                    <div
                      key={idx}
                      className="grid items-end gap-3 rounded-lg border border-border bg-muted/20 p-3 sm:grid-cols-[1fr_1fr_1fr_auto]"
                    >
                      <form.Field name={`repos[${idx}].repo`}>
                        {(sub) => (
                          <Field>
                            <FieldLabel>GitHub repo</FieldLabel>
                            <Input
                              value={sub.state.value}
                              onChange={(e) => sub.handleChange(e.target.value)}
                              placeholder="Zareix/zhermex"
                              className="font-mono text-base md:text-sm"
                            />
                          </Field>
                        )}
                      </form.Field>

                      <form.Field name={`repos[${idx}].t3_project`}>
                        {(sub) => (
                          <Field>
                            <FieldLabel>T3 project</FieldLabel>
                            <Input
                              value={sub.state.value}
                              onChange={(e) => sub.handleChange(e.target.value)}
                              placeholder="zhermex"
                              className="font-mono text-base md:text-sm"
                            />
                          </Field>
                        )}
                      </form.Field>

                      <form.Field name={`repos[${idx}].base_ref`}>
                        {(sub) => (
                          <Field>
                            <FieldLabel>Base ref (optional)</FieldLabel>
                            <Input
                              value={sub.state.value}
                              onChange={(e) => sub.handleChange(e.target.value)}
                              placeholder="origin/main"
                              className="font-mono text-base md:text-sm"
                            />
                          </Field>
                        )}
                      </form.Field>

                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        aria-label="Remove repository"
                        onClick={() => field.removeValue(idx)}
                      >
                        <TrashIcon className="size-4 text-muted-foreground hover:text-destructive" />
                      </Button>
                    </div>
                  ))}
                </div>
              )
            }
          </form.Field>
        </CardContent>
      </Card>

      {/* Orchestration & Tiers */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Models, Labels & Limits</CardTitle>
          <CardDescription>
            Configure run limits, retry cooldowns, label routing, and tier models.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <div className="grid gap-4 sm:grid-cols-2">
              <form.Field name="maxPerRun">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="code-max-per-run">Max issues per run</FieldLabel>
                    <Input
                      id="code-max-per-run"
                      type="number"
                      min={1}
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      className="font-mono text-base md:text-sm"
                    />
                  </Field>
                )}
              </form.Field>

              <form.Field name="retryAfterDays">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="code-retry-days">Retry cooldown (days)</FieldLabel>
                    <Input
                      id="code-retry-days"
                      type="number"
                      min={0}
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      className="font-mono text-base md:text-sm"
                    />
                  </Field>
                )}
              </form.Field>
            </div>

            <div className="grid gap-4 sm:grid-cols-2">
              <form.Field name="modelHigh">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="code-model-high">High tier model</FieldLabel>
                    <Input
                      id="code-model-high"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="antigravity:gemini-4-neon"
                      className="font-mono text-base md:text-sm"
                    />
                  </Field>
                )}
              </form.Field>

              <form.Field name="modelLow">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="code-model-low">Low tier model</FieldLabel>
                    <Input
                      id="code-model-low"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="antigravity:gemini-4-hydrogen"
                      className="font-mono text-base md:text-sm"
                    />
                  </Field>
                )}
              </form.Field>
            </div>

            <div className="grid gap-4 sm:grid-cols-2">
              <form.Field name="tierHighLabel">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="code-label-high">High tier label</FieldLabel>
                    <Input
                      id="code-label-high"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="tier:high"
                      className="font-mono text-base md:text-sm"
                    />
                  </Field>
                )}
              </form.Field>

              <form.Field name="tierLowLabel">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="code-label-low">Low tier label</FieldLabel>
                    <Input
                      id="code-label-low"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="tier:low"
                      className="font-mono text-base md:text-sm"
                    />
                  </Field>
                )}
              </form.Field>
            </div>

            <form.Field name="skipLabels">
              {(field) => (
                <Field>
                  <FieldLabel htmlFor="code-skip-labels">Skip labels (comma-separated)</FieldLabel>
                  <Input
                    id="code-skip-labels"
                    value={field.state.value}
                    onChange={(e) => field.handleChange(e.target.value)}
                    placeholder="wontfix, duplicate, manual-only"
                    className="font-mono text-base md:text-sm"
                  />
                  <FieldDescription>
                    Issues carrying any of these labels are marked <code>skipped</code> and never
                    auto-launched.
                  </FieldDescription>
                </Field>
              )}
            </form.Field>
          </FieldGroup>
        </CardContent>
      </Card>

      {/* Branch Cleanup */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Branch Cleanup</CardTitle>
          <CardDescription>
            Automatically clean up merged, closed, or orphaned remote feature branches.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <div className="grid gap-4 sm:grid-cols-2">
            <form.Field name="cleanupMode">
              {(field) => (
                <Field>
                  <FieldLabel htmlFor="code-cleanup-mode">Cleanup mode</FieldLabel>
                  <Select
                    value={field.state.value}
                    items={CLEANUP_MODE_ITEMS}
                    onValueChange={(val) => val && field.handleChange(val as CodeCleanupMode)}
                  >
                    <SelectTrigger id="code-cleanup-mode" className="w-full">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="off">Off</SelectItem>
                      <SelectItem value="dry_run">Dry run (report only)</SelectItem>
                      <SelectItem value="apply">Apply (delete remote branches)</SelectItem>
                    </SelectContent>
                  </Select>
                </Field>
              )}
            </form.Field>

            <form.Field name="orphanAfterDays">
              {(field) => (
                <Field>
                  <FieldLabel htmlFor="code-orphan-days">Orphan branch age (days)</FieldLabel>
                  <Input
                    id="code-orphan-days"
                    type="number"
                    min={0}
                    value={field.state.value}
                    onChange={(e) => field.handleChange(e.target.value)}
                    className="font-mono text-base md:text-sm"
                  />
                </Field>
              )}
            </form.Field>
          </div>
        </CardContent>
      </Card>

      <form.Subscribe selector={(s) => s.isDirty}>
        {(isDirty) => (
          <SettingsSaveBar
            isDirty={isDirty}
            isSaving={isSaving}
            onReset={() => {
              setErrorMsg(null)
              form.reset()
            }}
            label="Save code settings"
          />
        )}
      </form.Subscribe>
    </form>
  )
}
