import { CheckCircleIcon, PlugsConnectedIcon, WarningCircleIcon } from "@phosphor-icons/react"
import { useForm } from "@tanstack/react-form"
import { useMutation } from "@tanstack/react-query"
import { useState } from "react"

import { SettingsSaveBar } from "@/components/settings/SettingsSaveBar"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Field, FieldDescription, FieldGroup, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  ApiClientError,
  type CodeConnectionStatus,
  type CodeTestResult,
  type ConfigResponse,
  type GitHubIntegrationConfig,
  type GlobalConfig,
  type T3CodeIntegrationConfig,
  api,
} from "@/lib/api"

interface IntegrationsFormValues {
  t3Url: string
  t3PublicUrl: string
  t3ThreadUrlTemplate: string
  t3Token: string
  githubToken: string
}

function globalToFormValues(g: GlobalConfig): IntegrationsFormValues {
  return {
    t3Url: g.integrations?.t3_code.url ?? "",
    t3PublicUrl: g.integrations?.t3_code.public_url?.trim() || "https://app.t3.codes",
    t3ThreadUrlTemplate: g.integrations?.t3_code.thread_url_template ?? "",
    t3Token: g.integrations?.t3_code.token ?? "",
    githubToken: g.integrations?.github.token ?? "",
  }
}

function formValuesToIntegrations(v: IntegrationsFormValues): {
  t3_code: T3CodeIntegrationConfig
  github: GitHubIntegrationConfig
} {
  return {
    t3_code: {
      url: v.t3Url.trim(),
      public_url: v.t3PublicUrl.trim() || "https://app.t3.codes",
      thread_url_template: v.t3ThreadUrlTemplate.trim() || null,
      token: v.t3Token,
    },
    github: {
      token: v.githubToken,
    },
  }
}

function ConnectionStatusCard({ label, status }: { label: string; status: CodeConnectionStatus }) {
  return (
    <div className="flex items-start justify-between gap-3 rounded-lg border border-border bg-muted/20 p-3 text-xs">
      <div className="min-w-0 space-y-1">
        <div className="flex flex-wrap items-center gap-2">
          {status.ok ? (
            <CheckCircleIcon className="size-4 shrink-0 text-emerald-500" weight="fill" />
          ) : (
            <WarningCircleIcon className="size-4 shrink-0 text-destructive" weight="fill" />
          )}
          <span className="font-medium text-foreground">{label}</span>
          <Badge variant="outline" className="font-mono text-[10px]">
            {status.kind}
          </Badge>
          {status.identity && (
            <span className="truncate font-mono text-[11px] text-muted-foreground">
              {status.identity}
            </span>
          )}
        </div>
        {status.detail && <p className="text-muted-foreground">{status.detail}</p>}
        {status.error && <p className="text-destructive">{status.error}</p>}
      </div>
      <Badge variant={status.ok ? "secondary" : "destructive"} className="shrink-0 text-[10px]">
        {status.ok ? "Connected" : "Failed"}
      </Badge>
    </div>
  )
}

export function IntegrationsSettingsSection({
  data,
  onSave,
  isSaving,
}: {
  data: ConfigResponse
  onSave: (global: GlobalConfig) => Promise<void>
  isSaving: boolean
}) {
  const [testResult, setTestResult] = useState<CodeTestResult | null>(null)
  const [testError, setTestError] = useState<string | null>(null)

  const form = useForm({
    defaultValues: globalToFormValues(data.global),
    onSubmit: async ({ value }) => {
      await onSave({
        ...data.global,
        integrations: formValuesToIntegrations(value),
      })
    },
  })

  const testMutation = useMutation({
    mutationFn: (v: IntegrationsFormValues) => api.testCodeConnections(formValuesToIntegrations(v)),
    onSuccess: (res) => {
      setTestError(null)
      setTestResult(res)
    },
    onError: (err) => {
      setTestResult(null)
      setTestError(err instanceof ApiClientError ? err.message : "Connection test failed")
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
      <Card>
        <CardHeader>
          <CardTitle className="text-base">T3 Code Worker</CardTitle>
          <CardDescription>
            WebSocket/HTTP endpoint and bearer token for launching coding agent threads. Supports{" "}
            <code>{"${ENV_VAR}"}</code> and <code>{"${SECRET:...}"}</code>.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <div className="grid gap-4 sm:grid-cols-2">
              <form.Field name="t3Url">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="t3-url">API / WebSocket URL</FieldLabel>
                    <Input
                      id="t3-url"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="http://127.0.0.1:3773"
                      className="font-mono text-base md:text-sm"
                    />
                  </Field>
                )}
              </form.Field>

              <form.Field name="t3PublicUrl">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="t3-public-url">Public URL</FieldLabel>
                    <Input
                      id="t3-public-url"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      placeholder="https://app.t3.codes"
                      className="font-mono text-base md:text-sm"
                    />
                  </Field>
                )}
              </form.Field>
            </div>

            <form.Field name="t3ThreadUrlTemplate">
              {(field) => (
                <Field>
                  <FieldLabel htmlFor="t3-thread-template">
                    Thread URL template (optional)
                  </FieldLabel>
                  <Input
                    id="t3-thread-template"
                    value={field.state.value}
                    onChange={(e) => field.handleChange(e.target.value)}
                    placeholder="{public_url}/threads/{environment_id}/{thread_id}"
                    className="font-mono text-base md:text-sm"
                  />
                  <FieldDescription>
                    Custom clickable thread URL pattern. Placeholders: <code>{"{public_url}"}</code>
                    , <code>{"{environment_id}"}</code>, <code>{"{thread_id}"}</code>.
                  </FieldDescription>
                </Field>
              )}
            </form.Field>

            <form.Field name="t3Token">
              {(field) => (
                <Field>
                  <FieldLabel htmlFor="t3-token">T3 Code token</FieldLabel>
                  <Input
                    id="t3-token"
                    value={field.state.value}
                    onChange={(e) => field.handleChange(e.target.value)}
                    placeholder="${T3CODE_TOKEN}"
                    className="font-mono text-base md:text-sm"
                  />
                </Field>
              )}
            </form.Field>
          </FieldGroup>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="text-base">GitHub Issue Tracker</CardTitle>
          <CardDescription>
            Personal access token or fine-grained token used to scan issues, PRs, comments, and
            clean up merged branches.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-4">
          <form.Field name="githubToken">
            {(field) => (
              <Field>
                <FieldLabel htmlFor="github-token">GitHub token</FieldLabel>
                <Input
                  id="github-token"
                  value={field.state.value}
                  onChange={(e) => field.handleChange(e.target.value)}
                  placeholder="${GITHUB_TOKEN}"
                  className="font-mono text-base md:text-sm"
                />
              </Field>
            )}
          </form.Field>

          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border pt-3">
            <p className="text-xs text-muted-foreground">
              Verify both GitHub and T3 Code connectivity using the current form values.
            </p>
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={testMutation.isPending}
              onClick={() => testMutation.mutate(form.state.values)}
            >
              <PlugsConnectedIcon className="size-4" />
              <span>{testMutation.isPending ? "Testing..." : "Test connection"}</span>
            </Button>
          </div>

          {testError && (
            <Alert variant="destructive">
              <WarningCircleIcon className="size-4" />
              <AlertDescription>{testError}</AlertDescription>
            </Alert>
          )}

          {testResult && (
            <div className="space-y-2">
              <ConnectionStatusCard label="Tracker (GitHub)" status={testResult.tracker} />
              <ConnectionStatusCard label="Worker (T3 Code)" status={testResult.worker} />
            </div>
          )}
        </CardContent>
      </Card>

      <form.Subscribe selector={(s) => s.isDirty}>
        {(isDirty) => (
          <SettingsSaveBar
            isDirty={isDirty}
            isSaving={isSaving}
            onReset={() => form.reset()}
            label="Save integrations"
          />
        )}
      </form.Subscribe>
    </form>
  )
}
