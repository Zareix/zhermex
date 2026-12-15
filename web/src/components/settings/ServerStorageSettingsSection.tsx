import { useForm } from "@tanstack/react-form"

import { SettingsSaveBar } from "@/components/settings/SettingsSaveBar"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import {
  Field,
  FieldContent,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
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
import {
  type ConfigResponse,
  type GlobalConfig,
  type LogFormat,
  type StorageConfig,
  type UploadsConfig,
  DEFAULT_STORAGE_CONFIG,
  DEFAULT_UPLOADS_CONFIG,
} from "@/lib/api"

const LOG_FORMAT_ITEMS: Record<LogFormat, string> = {
  compact: "Compact (text)",
  json: "JSON (structured)",
}

interface ServerStorageFormValues {
  bind: string
  publicUrl: string
  cookieSecure: boolean
  sessionTtlDays: number
  logFormat: LogFormat
  uploadMaxFileMb: number
  uploadMaxFiles: number
  uploadMaxTotalMb: number
  uploadInlineTextKib: number
  uploadInlineTotalKib: number
  storageAutoVacuumMigrate: boolean
  retentionEnabled: boolean
  retentionArchivedDays: string
  retentionInactiveDays: string
  retentionRunEventsDays: string
  retentionVacuum: boolean
}

function uploadsToFormValues(
  u: UploadsConfig,
): Pick<
  ServerStorageFormValues,
  | "uploadMaxFileMb"
  | "uploadMaxFiles"
  | "uploadMaxTotalMb"
  | "uploadInlineTextKib"
  | "uploadInlineTotalKib"
> {
  return {
    uploadMaxFileMb: Math.round((u.max_file_bytes / (1024 * 1024)) * 10) / 10,
    uploadMaxFiles: u.max_files_per_message,
    uploadMaxTotalMb: Math.round((u.max_message_total_bytes / (1024 * 1024)) * 10) / 10,
    uploadInlineTextKib: Math.round(u.max_inline_text_bytes / 1024),
    uploadInlineTotalKib: Math.round(u.max_inline_total_bytes / 1024),
  }
}

function formValuesToUploads(v: ServerStorageFormValues): UploadsConfig {
  return {
    max_file_bytes: Math.max(1, Math.round(v.uploadMaxFileMb * 1024 * 1024)),
    max_files_per_message: Math.max(1, Math.round(v.uploadMaxFiles)),
    max_message_total_bytes: Math.max(1, Math.round(v.uploadMaxTotalMb * 1024 * 1024)),
    max_inline_text_bytes: Math.max(1, Math.round(v.uploadInlineTextKib * 1024)),
    max_inline_total_bytes: Math.max(1, Math.round(v.uploadInlineTotalKib * 1024)),
  }
}

function parseOptionalDays(raw: string): number | null {
  const trimmed = raw.trim()
  if (!trimmed) return null
  const n = Number(trimmed)
  if (!Number.isFinite(n) || n < 0) return null
  return Math.floor(n)
}

function formValuesToStorage(v: ServerStorageFormValues): StorageConfig {
  return {
    auto_vacuum_migrate: v.storageAutoVacuumMigrate,
    retention: {
      enabled: v.retentionEnabled,
      archived_sessions_days: parseOptionalDays(v.retentionArchivedDays),
      inactive_sessions_days: parseOptionalDays(v.retentionInactiveDays),
      run_events_days: parseOptionalDays(v.retentionRunEventsDays),
      vacuum: v.retentionVacuum,
    },
  }
}

function globalToServerStorageFormValues(g: GlobalConfig): ServerStorageFormValues {
  const storage = g.storage ?? DEFAULT_STORAGE_CONFIG
  const { retention } = storage
  return {
    bind: g.server.bind,
    publicUrl: g.server.public_url ?? "",
    cookieSecure: g.server.cookie_secure,
    sessionTtlDays: g.server.session_ttl_days,
    logFormat: g.server.log_format,
    ...uploadsToFormValues(g.uploads ?? DEFAULT_UPLOADS_CONFIG),
    storageAutoVacuumMigrate: storage.auto_vacuum_migrate,
    retentionEnabled: retention.enabled,
    retentionArchivedDays:
      retention.archived_sessions_days != null ? String(retention.archived_sessions_days) : "",
    retentionInactiveDays:
      retention.inactive_sessions_days != null ? String(retention.inactive_sessions_days) : "",
    retentionRunEventsDays:
      retention.run_events_days != null ? String(retention.run_events_days) : "",
    retentionVacuum: retention.vacuum,
  }
}

export function ServerStorageSettingsSection({
  data,
  onSave,
  isSaving,
}: {
  data: ConfigResponse
  onSave: (global: GlobalConfig) => Promise<void>
  isSaving: boolean
}) {
  const form = useForm({
    defaultValues: globalToServerStorageFormValues(data.global),
    onSubmit: async ({ value }) => {
      const trimmedPublicUrl = value.publicUrl.trim()
      await onSave({
        ...data.global,
        server: {
          bind: value.bind.trim() || "127.0.0.1:8787",
          public_url: trimmedPublicUrl === "" ? null : trimmedPublicUrl,
          cookie_secure: value.cookieSecure,
          session_ttl_days: Number(value.sessionTtlDays) || 30,
          log_format: value.logFormat,
        },
        uploads: formValuesToUploads(value),
        storage: formValuesToStorage(value),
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
      {/* Server & Auth */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Server & Auth</CardTitle>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <div className="grid gap-4 sm:grid-cols-3">
              <form.Field name="bind">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="srv-bind">Bind address</FieldLabel>
                    <Input
                      id="srv-bind"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(e.target.value)}
                      className="font-mono"
                    />
                  </Field>
                )}
              </form.Field>
              <form.Field name="sessionTtlDays">
                {(field) => (
                  <Field>
                    <FieldLabel htmlFor="srv-ttl">Session TTL (days)</FieldLabel>
                    <Input
                      id="srv-ttl"
                      type="number"
                      min="1"
                      max="365"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(Number(e.target.value))}
                    />
                  </Field>
                )}
              </form.Field>
              <form.Field name="logFormat">
                {(field) => (
                  <Field>
                    <FieldLabel
                      htmlFor="srv-log-format"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Log format</span>
                      <FieldHint>
                        Takes effect on server restart. Can also be overridden via{" "}
                        <code>--log-format</code> or <code>ZHERMEX_LOG_FORMAT</code>.
                      </FieldHint>
                    </FieldLabel>
                    <Select
                      value={field.state.value}
                      items={LOG_FORMAT_ITEMS}
                      onValueChange={(val) => {
                        if (val === "compact" || val === "json") {
                          field.handleChange(val)
                        }
                      }}
                    >
                      <SelectTrigger id="srv-log-format" className="w-full">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="compact">Compact (text)</SelectItem>
                        <SelectItem value="json">JSON (structured)</SelectItem>
                      </SelectContent>
                    </Select>
                  </Field>
                )}
              </form.Field>
            </div>
            <form.Field name="publicUrl">
              {(field) => (
                <Field>
                  <FieldLabel htmlFor="srv-public-url" className="inline-flex items-center gap-1.5">
                    <span>Public URL</span>
                    <FieldHint>
                      External base URL (e.g. <code>https://zhermex.example.com</code>) used for web
                      notification links. Supports <code>{"${ENV_VAR}"}</code> or{" "}
                      <code>ZHERMEX_PUBLIC_URL</code>.
                    </FieldHint>
                  </FieldLabel>
                  <Input
                    id="srv-public-url"
                    value={field.state.value}
                    onChange={(e) => field.handleChange(e.target.value)}
                    placeholder="https://zhermex.example.com"
                    className="font-mono"
                  />
                </Field>
              )}
            </form.Field>
            <form.Field name="cookieSecure">
              {(field) => (
                <Field orientation="horizontal" className="justify-between">
                  <FieldContent>
                    <FieldLabel
                      htmlFor="cookie-secure"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Secure session cookies</span>
                      <FieldHint>Enable when Zhermex is served behind HTTPS.</FieldHint>
                    </FieldLabel>
                  </FieldContent>
                  <Switch
                    id="cookie-secure"
                    checked={field.state.value}
                    onCheckedChange={(checked) => field.handleChange(checked)}
                  />
                </Field>
              )}
            </form.Field>
          </FieldGroup>
        </CardContent>
      </Card>

      {/* Uploads & Attachments */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Uploads &amp; Attachments</CardTitle>
          <CardDescription>
            Limits for chat file uploads (images, documents) enforced in the UI and by the server.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <div className="grid gap-4 sm:grid-cols-2">
              <form.Field name="uploadMaxFileMb">
                {(field) => (
                  <Field>
                    <FieldLabel
                      htmlFor="uploads-max-file"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Max file size (MiB)</span>
                      <FieldHint>Per-file upload limit (default 10 MiB).</FieldHint>
                    </FieldLabel>
                    <Input
                      id="uploads-max-file"
                      type="number"
                      min="0.1"
                      step="0.1"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(Number(e.target.value))}
                    />
                  </Field>
                )}
              </form.Field>
              <form.Field name="uploadMaxFiles">
                {(field) => (
                  <Field>
                    <FieldLabel
                      htmlFor="uploads-max-files"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Max attachments per message</span>
                      <FieldHint>Number of files per message (default 10).</FieldHint>
                    </FieldLabel>
                    <Input
                      id="uploads-max-files"
                      type="number"
                      min="1"
                      step="1"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(Number(e.target.value))}
                    />
                  </Field>
                )}
              </form.Field>
              <form.Field name="uploadMaxTotalMb">
                {(field) => (
                  <Field>
                    <FieldLabel
                      htmlFor="uploads-max-total"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Max total per message (MiB)</span>
                      <FieldHint>Combined size of all attachments (default 25 MiB).</FieldHint>
                    </FieldLabel>
                    <Input
                      id="uploads-max-total"
                      type="number"
                      min="0.1"
                      step="0.1"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(Number(e.target.value))}
                    />
                  </Field>
                )}
              </form.Field>
              <form.Field name="uploadInlineTextKib">
                {(field) => (
                  <Field>
                    <FieldLabel
                      htmlFor="uploads-inline-text"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Inline text file limit (KiB)</span>
                      <FieldHint>
                        Text files up to this size are inlined into the prompt (default 32 KiB).
                      </FieldHint>
                    </FieldLabel>
                    <Input
                      id="uploads-inline-text"
                      type="number"
                      min="1"
                      step="1"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(Number(e.target.value))}
                    />
                  </Field>
                )}
              </form.Field>
              <form.Field name="uploadInlineTotalKib">
                {(field) => (
                  <Field>
                    <FieldLabel
                      htmlFor="uploads-inline-total"
                      className="inline-flex items-center gap-1.5"
                    >
                      <span>Max total inline text per message (KiB)</span>
                      <FieldHint>Combined inline text budget (default 64 KiB).</FieldHint>
                    </FieldLabel>
                    <Input
                      id="uploads-inline-total"
                      type="number"
                      min="1"
                      step="1"
                      value={field.state.value}
                      onChange={(e) => field.handleChange(Number(e.target.value))}
                    />
                  </Field>
                )}
              </form.Field>
            </div>
          </FieldGroup>
        </CardContent>
      </Card>

      {/* Storage & Retention */}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Storage & Retention</CardTitle>
          <CardDescription>
            Opt-in SQLite retention for per-profile <code>state.db</code> (disabled by default).
            Purged messages are removed from full-text search; usage analytics (<code>runs</code>{" "}
            and <code>tool_executions</code>) are kept when only pruning <code>run_events</code>.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <form.Field name="retentionEnabled">
              {(field) => (
                <Field orientation="horizontal" className="items-center justify-between">
                  <FieldContent>
                    <FieldLabel htmlFor="retention-enabled">Enable automatic retention</FieldLabel>
                    <FieldDescription>
                      Runs during the 5-minute maintenance pass. Never touches active runs.
                    </FieldDescription>
                  </FieldContent>
                  <Switch
                    id="retention-enabled"
                    checked={field.state.value}
                    onCheckedChange={(checked) => field.handleChange(checked)}
                  />
                </Field>
              )}
            </form.Field>

            <form.Subscribe selector={(s) => s.values.retentionEnabled}>
              {(retentionEnabled) =>
                retentionEnabled ? (
                  <div className="space-y-4">
                    <div className="grid gap-4 sm:grid-cols-3">
                      <form.Field name="retentionArchivedDays">
                        {(field) => (
                          <Field>
                            <FieldLabel htmlFor="retention-archived-days">
                              Archived sessions (days)
                            </FieldLabel>
                            <Input
                              id="retention-archived-days"
                              type="number"
                              min={0}
                              value={field.state.value}
                              onChange={(e) => field.handleChange(e.target.value)}
                              placeholder="Keep forever"
                              className="font-mono"
                            />
                          </Field>
                        )}
                      </form.Field>

                      <form.Field name="retentionInactiveDays">
                        {(field) => (
                          <Field>
                            <FieldLabel htmlFor="retention-inactive-days">
                              Inactive sessions (days)
                            </FieldLabel>
                            <Input
                              id="retention-inactive-days"
                              type="number"
                              min={0}
                              value={field.state.value}
                              onChange={(e) => field.handleChange(e.target.value)}
                              placeholder="Keep forever"
                              className="font-mono"
                            />
                          </Field>
                        )}
                      </form.Field>

                      <form.Field name="retentionRunEventsDays">
                        {(field) => (
                          <Field>
                            <FieldLabel htmlFor="retention-run-events-days">
                              Finished run events (days)
                            </FieldLabel>
                            <Input
                              id="retention-run-events-days"
                              type="number"
                              min={0}
                              value={field.state.value}
                              onChange={(e) => field.handleChange(e.target.value)}
                              placeholder="Keep forever"
                              className="font-mono"
                            />
                          </Field>
                        )}
                      </form.Field>
                    </div>

                    <form.Field name="retentionVacuum">
                      {(field) => (
                        <Field orientation="horizontal" className="items-center justify-between">
                          <FieldContent>
                            <FieldLabel htmlFor="retention-vacuum">
                              Reclaim free pages (vacuum)
                            </FieldLabel>
                            <FieldDescription>
                              Runs incremental vacuum when freelist exceeds 256 pages (~1 MiB).
                            </FieldDescription>
                          </FieldContent>
                          <Switch
                            id="retention-vacuum"
                            checked={field.state.value}
                            onCheckedChange={(checked) => field.handleChange(checked)}
                          />
                        </Field>
                      )}
                    </form.Field>
                  </div>
                ) : null
              }
            </form.Subscribe>

            <Separator />

            <form.Field name="storageAutoVacuumMigrate">
              {(field) => (
                <Field orientation="horizontal" className="items-center justify-between">
                  <FieldContent>
                    <FieldLabel htmlFor="storage-autovacuum-migrate">
                      Auto-migrate to incremental vacuum
                    </FieldLabel>
                    <FieldDescription>
                      One-shot VACUUM when opening legacy databases without incremental vacuum.
                    </FieldDescription>
                  </FieldContent>
                  <Switch
                    id="storage-autovacuum-migrate"
                    checked={field.state.value}
                    onCheckedChange={(checked) => field.handleChange(checked)}
                  />
                </Field>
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
            label="Save server & storage"
          />
        )}
      </form.Subscribe>
    </form>
  )
}
