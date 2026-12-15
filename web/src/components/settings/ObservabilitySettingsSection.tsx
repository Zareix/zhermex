import { PlusIcon, TrashIcon } from "@phosphor-icons/react"
import { useForm } from "@tanstack/react-form"

import { SettingsSaveBar } from "@/components/settings/SettingsSaveBar"
import { Badge } from "@/components/ui/badge"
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
import { type ConfigResponse, type GlobalConfig, type OtlpProtocol } from "@/lib/api"

interface KeyValueRow {
  key: string
  value: string
}

const OTLP_PROTOCOL_ITEMS: Record<OtlpProtocol, string> = {
  http_protobuf: "HTTP / Protobuf",
  grpc: "gRPC",
}

interface ObservabilityFormValues {
  otlpEnabled: boolean
  otlpEndpoint: string
  otlpProtocol: OtlpProtocol
  otlpServiceName: string
  otlpCaptureContent: boolean
  otlpHeaders: KeyValueRow[]
}

function globalToObservabilityFormValues(g: GlobalConfig): ObservabilityFormValues {
  const { otlp } = g.observability
  return {
    otlpEnabled: otlp.enabled,
    otlpEndpoint: otlp.endpoint,
    otlpProtocol: otlp.protocol,
    otlpServiceName: otlp.service_name,
    otlpCaptureContent: otlp.capture_content,
    otlpHeaders: Object.entries(otlp.headers).map(([key, value]) => ({ key, value })),
  }
}

export function ObservabilitySettingsSection({
  data,
  onSave,
  isSaving,
}: {
  data: ConfigResponse
  onSave: (global: GlobalConfig) => Promise<void>
  isSaving: boolean
}) {
  const form = useForm({
    defaultValues: globalToObservabilityFormValues(data.global),
    onSubmit: async ({ value }) => {
      const otlpHeaders: Record<string, string> = {}
      for (const row of value.otlpHeaders) {
        const key = row.key.trim()
        if (key) otlpHeaders[key] = row.value
      }

      await onSave({
        ...data.global,
        observability: {
          ...data.global.observability,
          otlp: {
            enabled: value.otlpEnabled,
            endpoint: value.otlpEndpoint.trim(),
            protocol: value.otlpProtocol,
            service_name: value.otlpServiceName.trim() || "zhermex",
            headers: otlpHeaders,
            capture_content: value.otlpCaptureContent,
          },
        },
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
      <Card>
        <CardHeader className="flex flex-row flex-wrap items-start justify-between gap-2">
          <div>
            <CardTitle className="text-base">OpenTelemetry (OTLP GenAI Traces)</CardTitle>
            <CardDescription>
              Opt-in OTLP exporter compatible with Langfuse, Arize Phoenix, Grafana Tempo, and
              Jaeger. Changes to OTLP exporter settings take effect on server restart.
            </CardDescription>
          </div>
          <Badge variant="outline">Restart required</Badge>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <form.Field name="otlpEnabled">
              {(field) => (
                <Field orientation="horizontal" className="justify-between">
                  <FieldContent>
                    <FieldLabel htmlFor="otlp-enabled" className="inline-flex items-center gap-1.5">
                      <span>Enable OTLP trace export</span>
                      <FieldHint>Zero overhead when disabled.</FieldHint>
                    </FieldLabel>
                  </FieldContent>
                  <Switch
                    id="otlp-enabled"
                    checked={field.state.value}
                    onCheckedChange={(checked) => field.handleChange(checked)}
                  />
                </Field>
              )}
            </form.Field>

            <form.Subscribe selector={(s) => s.values.otlpEnabled}>
              {(otlpEnabled) =>
                otlpEnabled ? (
                  <>
                    <div className="grid gap-4 sm:grid-cols-3">
                      <form.Field name="otlpEndpoint">
                        {(field) => (
                          <Field className="sm:col-span-2">
                            <FieldLabel htmlFor="otlp-endpoint">Endpoint</FieldLabel>
                            <Input
                              id="otlp-endpoint"
                              value={field.state.value}
                              onChange={(e) => field.handleChange(e.target.value)}
                              placeholder="${OTEL_EXPORTER_OTLP_ENDPOINT}"
                              className="font-mono"
                            />
                          </Field>
                        )}
                      </form.Field>
                      <form.Field name="otlpProtocol">
                        {(field) => (
                          <Field>
                            <FieldLabel htmlFor="otlp-protocol">Protocol</FieldLabel>
                            <Select
                              value={field.state.value}
                              items={OTLP_PROTOCOL_ITEMS}
                              onValueChange={(val) => {
                                if (val === "http_protobuf" || val === "grpc") {
                                  field.handleChange(val)
                                }
                              }}
                            >
                              <SelectTrigger id="otlp-protocol" className="w-full">
                                <SelectValue />
                              </SelectTrigger>
                              <SelectContent>
                                <SelectItem value="http_protobuf">HTTP / Protobuf</SelectItem>
                                <SelectItem value="grpc">gRPC</SelectItem>
                              </SelectContent>
                            </Select>
                          </Field>
                        )}
                      </form.Field>
                    </div>

                    <div className="grid gap-4 sm:grid-cols-2">
                      <form.Field name="otlpServiceName">
                        {(field) => (
                          <Field>
                            <FieldLabel htmlFor="otlp-service-name">Service name</FieldLabel>
                            <Input
                              id="otlp-service-name"
                              value={field.state.value}
                              onChange={(e) => field.handleChange(e.target.value)}
                              placeholder="zhermex"
                              className="font-mono"
                            />
                          </Field>
                        )}
                      </form.Field>
                      <form.Field name="otlpCaptureContent">
                        {(field) => (
                          <Field
                            orientation="horizontal"
                            className="items-center justify-between pt-4"
                          >
                            <FieldContent>
                              <FieldLabel
                                htmlFor="otlp-capture-content"
                                className="inline-flex items-center gap-1.5"
                              >
                                <span>Capture prompt & tool content</span>
                                <FieldHint>
                                  Privacy-first default is off (exports metadata, timings, and
                                  tokens only).
                                </FieldHint>
                              </FieldLabel>
                            </FieldContent>
                            <Switch
                              id="otlp-capture-content"
                              checked={field.state.value}
                              onCheckedChange={(checked) => field.handleChange(checked)}
                            />
                          </Field>
                        )}
                      </form.Field>
                    </div>

                    <Separator />

                    <form.Field name="otlpHeaders" mode="array">
                      {(field) => (
                        <div className="space-y-2.5">
                          <div className="flex items-center justify-between">
                            <div className="inline-flex items-center gap-1.5">
                              <p className="text-sm font-medium">OTLP headers</p>
                              <FieldHint>
                                Supports <code>{"${ENV_VAR}"}</code> placeholders (e.g.{" "}
                                <code>Authorization</code>).
                              </FieldHint>
                            </div>
                            <Button
                              type="button"
                              variant="outline"
                              size="xs"
                              onClick={() => field.pushValue({ key: "", value: "" })}
                            >
                              <PlusIcon className="size-3.5" />
                              <span>Add header</span>
                            </Button>
                          </div>
                          {field.state.value.length === 0 ? (
                            <p className="text-xs text-muted-foreground">No custom OTLP headers.</p>
                          ) : (
                            <div className="space-y-2">
                              {field.state.value.map((_, idx) => (
                                <div key={idx} className="flex items-center gap-2">
                                  <form.Field name={`otlpHeaders[${idx}].key`}>
                                    {(sub) => (
                                      <Input
                                        value={sub.state.value}
                                        onChange={(e) => sub.handleChange(e.target.value)}
                                        placeholder="Authorization"
                                        className="font-mono"
                                      />
                                    )}
                                  </form.Field>
                                  <form.Field name={`otlpHeaders[${idx}].value`}>
                                    {(sub) => (
                                      <Input
                                        value={sub.state.value}
                                        onChange={(e) => sub.handleChange(e.target.value)}
                                        placeholder="Bearer ${OTEL_EXPORTER_OTLP_AUTH}"
                                        className="font-mono"
                                      />
                                    )}
                                  </form.Field>
                                  <Button
                                    type="button"
                                    variant="ghost"
                                    size="icon-sm"
                                    aria-label="Remove header"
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
                  </>
                ) : (
                  <p className="text-xs text-muted-foreground">
                    OTLP trace export is off — zero runtime overhead.
                  </p>
                )
              }
            </form.Subscribe>
          </FieldGroup>
        </CardContent>
      </Card>

      <form.Subscribe selector={(s) => s.isDirty}>
        {(isDirty) => (
          <SettingsSaveBar
            isDirty={isDirty}
            isSaving={isSaving}
            onReset={() => form.reset()}
            label="Save observability"
          />
        )}
      </form.Subscribe>
    </form>
  )
}
