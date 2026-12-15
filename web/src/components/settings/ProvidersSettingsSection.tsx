import { CaretDownIcon, PlusIcon, TrashIcon } from "@phosphor-icons/react"
import { useForm } from "@tanstack/react-form"

import { SettingsSaveBar } from "@/components/settings/SettingsSaveBar"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { type ConfigResponse, type GlobalConfig, type ProviderConfig } from "@/lib/api"

interface ProviderRow {
  name: string
  base_url: string
  api_key: string
  default_headers: Record<string, string>
}

function globalToProviders(g: GlobalConfig): ProviderRow[] {
  return Object.entries(g.providers).map(([name, cfg]) => ({
    name,
    base_url: cfg.base_url,
    api_key: cfg.api_key,
    default_headers: cfg.default_headers,
  }))
}

function providersToRecord(rows: ProviderRow[]): Record<string, ProviderConfig> {
  const providers: Record<string, ProviderConfig> = {}
  for (const p of rows) {
    const key = p.name.trim()
    if (!key) continue
    providers[key] = {
      kind: "openai_compat",
      base_url: p.base_url.trim(),
      api_key: p.api_key,
      default_headers: p.default_headers,
    }
  }
  return providers
}

export function ProvidersSettingsSection({
  data,
  onSave,
  isSaving,
}: {
  data: ConfigResponse
  onSave: (global: GlobalConfig) => Promise<void>
  isSaving: boolean
}) {
  const form = useForm({
    defaultValues: {
      providers: globalToProviders(data.global),
    },
    onSubmit: async ({ value }) => {
      await onSave({
        ...data.global,
        providers: providersToRecord(value.providers),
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
        <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-2">
          <div>
            <CardTitle className="text-base">LLM Providers</CardTitle>
            <CardDescription>
              OpenAI-compatible endpoints shared across profiles. Reference API keys via{" "}
              <code>{"${ENV_VAR}"}</code>.
            </CardDescription>
          </div>
          <form.Field name="providers" mode="array">
            {(field) => (
              <Button
                type="button"
                variant="outline"
                size="xs"
                onClick={() =>
                  field.pushValue({
                    name: "",
                    base_url: "https://api.openai.com/v1",
                    api_key: "${OPENAI_API_KEY}",
                    default_headers: {},
                  })
                }
              >
                <PlusIcon className="size-3.5" />
                <span>Add provider</span>
              </Button>
            )}
          </form.Field>
        </CardHeader>
        <CardContent>
          <form.Field name="providers" mode="array">
            {(field) =>
              field.state.value.length === 0 ? (
                <p className="text-xs text-muted-foreground">
                  No providers configured yet. Click <strong>Add provider</strong> to add an
                  OpenAI-compatible endpoint.
                </p>
              ) : (
                <div className="space-y-3">
                  {field.state.value.map((prov, idx) => (
                    <Collapsible
                      key={idx}
                      defaultOpen={field.state.value.length <= 2 || !prov.name}
                      className="rounded-lg border border-border bg-muted/20 p-3.5"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <CollapsibleTrigger className="group/prov flex min-w-0 flex-1 cursor-pointer items-center gap-2 text-left outline-none">
                          <CaretDownIcon className="size-3.5 shrink-0 text-muted-foreground transition-transform group-aria-expanded/prov:rotate-180" />
                          <span className="truncate font-mono text-sm font-medium">
                            {prov.name || "Untitled provider"}
                          </span>
                          <Badge variant="outline" className="shrink-0 font-mono text-[10px]">
                            openai_compat
                          </Badge>
                          {prov.base_url && (
                            <span className="min-w-0 truncate font-mono text-xs text-muted-foreground">
                              {prov.base_url}
                            </span>
                          )}
                        </CollapsibleTrigger>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-xs"
                          aria-label="Remove provider"
                          onClick={(e) => {
                            e.stopPropagation()
                            field.removeValue(idx)
                          }}
                        >
                          <TrashIcon className="size-3.5 text-muted-foreground hover:text-destructive" />
                        </Button>
                      </div>

                      <CollapsibleContent className="mt-3 space-y-3">
                        <div className="grid gap-3 sm:grid-cols-3">
                          <form.Field name={`providers[${idx}].name`}>
                            {(sub) => (
                              <Field>
                                <FieldLabel>Name</FieldLabel>
                                <Input
                                  value={sub.state.value}
                                  onChange={(e) => sub.handleChange(e.target.value)}
                                  placeholder="opencode_go"
                                  className="font-mono"
                                />
                              </Field>
                            )}
                          </form.Field>
                          <form.Field name={`providers[${idx}].base_url`}>
                            {(sub) => (
                              <Field className="sm:col-span-2">
                                <FieldLabel>Base URL</FieldLabel>
                                <Input
                                  value={sub.state.value}
                                  onChange={(e) => sub.handleChange(e.target.value)}
                                  placeholder="https://opencode.ai/zen/go/v1"
                                  className="font-mono"
                                />
                              </Field>
                            )}
                          </form.Field>
                        </div>
                        <form.Field name={`providers[${idx}].api_key`}>
                          {(sub) => (
                            <Field>
                              <FieldLabel>API Key / Env reference</FieldLabel>
                              <Input
                                value={sub.state.value}
                                onChange={(e) => sub.handleChange(e.target.value)}
                                placeholder="${OPENCODE_GO_API_KEY}"
                                className="font-mono"
                              />
                            </Field>
                          )}
                        </form.Field>
                        {prov.name === "" && (
                          <p className="text-[11px] text-muted-foreground">
                            Give this provider a short slug name (e.g. <code>openrouter</code>).
                          </p>
                        )}
                      </CollapsibleContent>
                    </Collapsible>
                  ))}
                </div>
              )
            }
          </form.Field>
        </CardContent>
      </Card>

      <form.Subscribe selector={(s) => s.isDirty}>
        {(isDirty) => (
          <SettingsSaveBar
            isDirty={isDirty}
            isSaving={isSaving}
            onReset={() => form.reset()}
            label="Save providers"
          />
        )}
      </form.Subscribe>
    </form>
  )
}
