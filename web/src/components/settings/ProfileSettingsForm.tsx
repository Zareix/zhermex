import { PlusIcon, TrashIcon } from "@phosphor-icons/react"
import { useForm } from "@tanstack/react-form"

import { ProviderModelField } from "@/components/ModelSelector"
import { SettingsSaveBar } from "@/components/settings/SettingsSaveBar"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Field, FieldContent, FieldGroup, FieldLabel } from "@/components/ui/field"
import { FieldHint } from "@/components/ui/field-hint"
import { Input } from "@/components/ui/input"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Separator } from "@/components/ui/separator"
import { Switch } from "@/components/ui/switch"
import { Textarea } from "@/components/ui/textarea"
import { type ConfigResponse, type ProfileConfig } from "@/lib/api"
import { useNewChatAvatarInteractive } from "@/lib/preferences"

export interface EnvRow {
  key: string
  value: string
}

interface ProfileFormValues {
  modelProvider: string
  modelName: string
  temperature: string
  maxTokens: string
  useVisionOverride: boolean
  visionProvider: string
  visionModelName: string
  compactionMode: "tokens" | "percent"
  compactionThreshold: number
  compactionPercent: string
  contextWindow: string
  defaultNotifier: string
  onLongRunSecs: string
  onCronFailure: boolean
  envRows: EnvRow[]
}

function profileToFormValues(p: ProfileConfig): ProfileFormValues {
  return {
    modelProvider: p.model.provider,
    modelName: p.model.name,
    temperature: p.model.temperature != null ? String(p.model.temperature) : "",
    maxTokens: p.model.max_tokens != null ? String(p.model.max_tokens) : "",
    useVisionOverride: p.vision_model != null,
    visionProvider: p.vision_model?.provider ?? p.model.provider,
    visionModelName: p.vision_model?.name ?? p.model.name,
    compactionMode: p.context.compaction_percent != null ? "percent" : "tokens",
    compactionThreshold: p.context.compaction_threshold_tokens ?? 100_000,
    compactionPercent:
      p.context.compaction_percent != null ? String(p.context.compaction_percent) : "",
    contextWindow:
      p.context.context_window_tokens != null ? String(p.context.context_window_tokens) : "",
    defaultNotifier: p.notifications.default_notifier ?? "__none__",
    onLongRunSecs:
      p.notifications.on_long_run_secs != null ? String(p.notifications.on_long_run_secs) : "",
    onCronFailure: p.notifications.on_cron_failure,
    envRows: Object.entries(p.env).map(([key, value]) => ({ key, value })),
  }
}

function formValuesToProfile(v: ProfileFormValues, base: ProfileConfig): ProfileConfig {
  const temp = v.temperature.trim() === "" ? null : Number(v.temperature)
  const maxTokens = v.maxTokens.trim() === "" ? null : Number(v.maxTokens)
  const longRunSecs = v.onLongRunSecs.trim() === "" ? null : Number(v.onLongRunSecs)

  const env: Record<string, string> = {}
  for (const row of v.envRows) {
    const k = row.key.trim()
    if (k) env[k] = row.value
  }

  return {
    ...base,
    model: {
      provider: v.modelProvider,
      name: v.modelName.trim(),
      temperature: temp !== null && !Number.isNaN(temp) ? temp : null,
      max_tokens: maxTokens !== null && !Number.isNaN(maxTokens) ? maxTokens : null,
    },
    vision_model: v.useVisionOverride
      ? {
          provider: v.visionProvider,
          name: v.visionModelName.trim(),
          temperature: 0.3,
          max_tokens: 4096,
        }
      : null,
    context: {
      // Only the chosen mode is persisted: percent mode clears the fixed
      // threshold, tokens mode clears the percent.
      compaction_threshold_tokens:
        v.compactionMode === "tokens" ? Number(v.compactionThreshold) || 100000 : null,
      compaction_percent:
        v.compactionMode === "percent" &&
        v.compactionPercent.trim() !== "" &&
        !Number.isNaN(Number(v.compactionPercent))
          ? Number(v.compactionPercent)
          : null,
      context_window_tokens:
        v.contextWindow.trim() !== "" && !Number.isNaN(Number(v.contextWindow))
          ? Number(v.contextWindow)
          : null,
    },
    notifications: {
      default_notifier: v.defaultNotifier === "__none__" ? null : v.defaultNotifier,
      on_long_run_secs: longRunSecs !== null && !Number.isNaN(longRunSecs) ? longRunSecs : null,
      on_cron_failure: v.onCronFailure,
    },
    env,
  }
}

export function ProfileSettingsForm({
  data,
  onSave,
  isSaving,
}: {
  data: ConfigResponse
  onSave: (profile: ProfileConfig) => Promise<void>
  isSaving: boolean
}) {
  const [avatarInteractive, setAvatarInteractive] = useNewChatAvatarInteractive()
  const form = useForm({
    defaultValues: profileToFormValues(data.profile),
    onSubmit: async ({ value }) => {
      await onSave(formValuesToProfile(value, data.profile))
    },
  })

  const providerOptions = Array.from(
    new Set([...data.providers, data.profile.model.provider].filter(Boolean)),
  )
  const notifierOptions = Array.from(
    new Set([...data.notifiers, data.profile.notifications.default_notifier ?? ""].filter(Boolean)),
  )
  const notifierItems: Record<string, string> = {
    __none__: "None (disabled)",
    ...Object.fromEntries(notifierOptions.map((n) => [n, n])),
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
      {/* Web interface preference (client-side only) */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Web interface</CardTitle>
          <CardDescription>
            Browser-local display preference (not saved to profile.yaml).
          </CardDescription>
        </CardHeader>
        <CardContent>
          <Field orientation="horizontal" className="justify-between">
            <FieldContent>
              <FieldLabel htmlFor="newchat-avatar-interactive">
                Interactive New chat avatar
              </FieldLabel>
              <FieldHint>
                Lets the large avatar follow the pointer and jump/turn when clicked.
              </FieldHint>
            </FieldContent>
            <Switch
              id="newchat-avatar-interactive"
              checked={avatarInteractive}
              onCheckedChange={setAvatarInteractive}
            />
          </Field>
        </CardContent>
      </Card>

      {/* Model Card */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Model & Vision</CardTitle>
          <CardDescription>
            Primary inference model and optional dedicated vision model for this profile.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <div className="grid gap-4 sm:grid-cols-2">
              <form.Field name="modelProvider">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="model-provider">Provider</FieldLabel>
                    <Select
                      value={field.state.value}
                      onValueChange={(val) => val && field.handleChange(val)}
                    >
                      <SelectTrigger id="model-provider" className="w-full">
                        <SelectValue placeholder="Select provider" />
                      </SelectTrigger>
                      <SelectContent>
                        {providerOptions.map((p) => (
                          <SelectItem key={p} value={p}>
                            {p}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </Field>
                )}
              </form.Field>

              <form.Subscribe selector={(s) => s.values.modelProvider}>
                {(activeProvider) => (
                  <form.Field name="modelName">
                    {(field) => (
                      <Field>
                        <FieldLabel htmlFor="model-name">Default model</FieldLabel>
                        <ProviderModelField
                          id="model-name"
                          provider={activeProvider}
                          value={field.state.value}
                          onBlur={field.handleBlur}
                          onChange={(val) => field.handleChange(val)}
                          placeholder="deepseek-v4.1-flash"
                        />
                      </Field>
                    )}
                  </form.Field>
                )}
              </form.Subscribe>
            </div>

            <div className="grid gap-4 sm:grid-cols-2">
              <form.Field name="temperature">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="model-temp">Temperature</FieldLabel>
                    <Input
                      id="model-temp"
                      type="number"
                      step="any"
                      min="0"
                      max="2"
                      value={field.state.value}
                      onBlur={field.handleBlur}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="0.7"
                    />
                  </Field>
                )}
              </form.Field>

              <form.Field name="maxTokens">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="model-max-tokens">Max output tokens</FieldLabel>
                    <Input
                      id="model-max-tokens"
                      type="number"
                      min="256"
                      value={field.state.value}
                      onBlur={field.handleBlur}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="8192"
                    />
                  </Field>
                )}
              </form.Field>
            </div>

            <Separator />

            <form.Field name="useVisionOverride">
              {(field) => (
                <Field orientation="horizontal" className="justify-between">
                  <FieldContent>
                    <FieldLabel
                      htmlFor="vision-override"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Dedicated vision model</span>
                      <FieldHint>
                        Override the model used by <code>vision_analyze</code>.
                      </FieldHint>
                    </FieldLabel>
                  </FieldContent>
                  <Switch
                    id="vision-override"
                    checked={field.state.value}
                    onCheckedChange={(checked) => field.handleChange(checked)}
                  />
                </Field>
              )}
            </form.Field>

            <form.Subscribe selector={(s) => s.values.useVisionOverride}>
              {(useVision) =>
                useVision ? (
                  <div className="grid gap-4 sm:grid-cols-2">
                    <form.Field name="visionProvider">
                      {(field) => (
                        <Field>
                          <FieldLabel htmlFor="vision-provider">Vision provider</FieldLabel>
                          <Select
                            value={field.state.value}
                            onValueChange={(val) => val && field.handleChange(val)}
                          >
                            <SelectTrigger id="vision-provider" className="w-full">
                              <SelectValue />
                            </SelectTrigger>
                            <SelectContent>
                              {providerOptions.map((p) => (
                                <SelectItem key={p} value={p}>
                                  {p}
                                </SelectItem>
                              ))}
                            </SelectContent>
                          </Select>
                        </Field>
                      )}
                    </form.Field>
                    <form.Subscribe selector={(s) => s.values.visionProvider}>
                      {(activeVisionProvider) => (
                        <form.Field name="visionModelName">
                          {(field) => (
                            <Field>
                              <FieldLabel htmlFor="vision-model-name">Vision model</FieldLabel>
                              <ProviderModelField
                                id="vision-model-name"
                                provider={activeVisionProvider}
                                value={field.state.value}
                                onBlur={field.handleBlur}
                                onChange={(val) => field.handleChange(val)}
                              />
                            </Field>
                          )}
                        </form.Field>
                      )}
                    </form.Subscribe>
                  </div>
                ) : null
              }
            </form.Subscribe>
          </FieldGroup>
        </CardContent>
      </Card>

      {/* Context & Compaction Card */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Context &amp; Compaction</CardTitle>
          <CardDescription>
            Control when long conversations are summarized automatically and override the context
            window gauge.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <div className="grid gap-4 sm:grid-cols-2">
              <form.Subscribe selector={(s) => s.values.compactionMode}>
                {(mode) => (
                  <Field>
                    <FieldLabel>Compaction limit</FieldLabel>
                    <form.Field name="compactionMode">
                      {(f) => (
                        <div
                          role="radiogroup"
                          aria-label="Compaction limit mode"
                          className="flex gap-1"
                        >
                          {(["tokens", "percent"] as const).map((m) => (
                            <button
                              key={m}
                              type="button"
                              role="radio"
                              aria-checked={f.state.value === m}
                              onClick={() => f.handleChange(m)}
                              className={`rounded-md border px-2 py-1 text-xs transition-colors ${
                                f.state.value === m
                                  ? "border-primary bg-primary/10 text-primary"
                                  : "border-border bg-transparent text-muted-foreground hover:text-foreground"
                              }`}
                            >
                              {m === "tokens" ? "Fixed tokens" : "% of window"}
                            </button>
                          ))}
                        </div>
                      )}
                    </form.Field>
                    {mode === "percent" ? (
                      <form.Field name="compactionPercent">
                        {(field) => (
                          <Input
                            id="compact-percent"
                            type="number"
                            min="1"
                            max="100"
                            value={field.state.value}
                            onBlur={field.handleBlur}
                            onChange={(e) => field.handleChange(e.target.value)}
                            placeholder="e.g. 80"
                          />
                        )}
                      </form.Field>
                    ) : (
                      <form.Field name="compactionThreshold">
                        {(field) => (
                          <Input
                            id="compact-tokens"
                            type="number"
                            min="10000"
                            value={field.state.value}
                            onChange={(e) => field.handleChange(Number(e.target.value))}
                          />
                        )}
                      </form.Field>
                    )}
                  </Field>
                )}
              </form.Subscribe>

              <form.Field name="contextWindow">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="context-window">Context window</FieldLabel>
                    <Input
                      id="context-window"
                      type="number"
                      min="1000"
                      value={field.state.value}
                      onBlur={field.handleBlur}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="Auto (provider)"
                    />
                  </Field>
                )}
              </form.Field>
            </div>
          </FieldGroup>
        </CardContent>
      </Card>

      {/* Notifications & Env Card */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Notifications & Environment</CardTitle>
          <CardDescription>
            Push notification rules (Bark/webhooks) and profile-scoped environment variables.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <div className="grid gap-4 sm:grid-cols-2">
              <form.Field name="defaultNotifier">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="default-notifier">Default notifier</FieldLabel>
                    <Select
                      value={field.state.value}
                      items={notifierItems}
                      onValueChange={(val) => val && field.handleChange(val)}
                    >
                      <SelectTrigger id="default-notifier" className="w-full">
                        <SelectValue placeholder="None (disabled)" />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="__none__">None (disabled)</SelectItem>
                        {notifierOptions.map((n) => (
                          <SelectItem key={n} value={n}>
                            {n}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </Field>
                )}
              </form.Field>
              <form.Field name="onLongRunSecs">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="long-run-secs">Notify on long runs (s)</FieldLabel>
                    <Input
                      id="long-run-secs"
                      type="number"
                      min="0"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="60 (empty to disable)"
                    />
                  </Field>
                )}
              </form.Field>
            </div>

            <form.Field name="onCronFailure">
              {(field) => (
                <Field orientation="horizontal" className="justify-between">
                  <FieldContent>
                    <FieldLabel htmlFor="cron-failure" className="inline-flex items-center gap-1.5">
                      <span>Notify on cron failure</span>
                      <FieldHint>
                        Automatically push an alert if a scheduled prompt or script fails.
                      </FieldHint>
                    </FieldLabel>
                  </FieldContent>
                  <Switch
                    id="cron-failure"
                    checked={field.state.value}
                    onCheckedChange={(checked) => field.handleChange(checked)}
                  />
                </Field>
              )}
            </form.Field>

            <Separator />

            <form.Field name="envRows" mode="array">
              {(field) => (
                <div className="space-y-2.5">
                  <div className="flex items-center justify-between">
                    <div className="inline-flex items-center gap-1.5">
                      <p className="text-sm font-medium">Profile environment variables</p>
                      <FieldHint>
                        Passed to <code>terminal</code> and <code>execute_code</code>. Supports{" "}
                        <code>{"${ENV_VAR}"}</code>.
                      </FieldHint>
                    </div>
                    <Button
                      type="button"
                      variant="outline"
                      size="xs"
                      onClick={() => field.pushValue({ key: "", value: "" })}
                    >
                      <PlusIcon className="size-3.5" />
                      <span>Add var</span>
                    </Button>
                  </div>

                  {field.state.value.length === 0 ? (
                    <p className="text-xs text-muted-foreground">No custom profile variables.</p>
                  ) : (
                    <div className="space-y-2">
                      {field.state.value.map((_, idx) => (
                        <div key={idx} className="flex items-start gap-2">
                          <form.Field name={`envRows[${idx}].key`}>
                            {(sub) => (
                              <Input
                                value={sub.state.value}
                                onChange={(e) => sub.handleChange(e.target.value)}
                                placeholder="KEY"
                                className="font-mono"
                              />
                            )}
                          </form.Field>
                          <form.Field name={`envRows[${idx}].value`}>
                            {(sub) => (
                              <Textarea
                                value={sub.state.value}
                                onChange={(e) => sub.handleChange(e.target.value)}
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
                            onClick={() => field.removeValue(idx)}
                          >
                            <TrashIcon className="size-4 text-muted-foreground hover:text-destructive" />
                          </Button>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )}
            </form.Field>
          </FieldGroup>
        </CardContent>
      </Card>

      <form.Subscribe selector={(s) => s.isDirty}>
        {(isDirty) => (
          <SettingsSaveBar
            isDirty={isDirty}
            isSaving={isSaving}
            onReset={() => form.reset()}
            label="Save profile settings"
          />
        )}
      </form.Subscribe>
    </form>
  )
}
