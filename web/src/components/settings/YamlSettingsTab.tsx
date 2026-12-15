import { useState } from "react"

import { SettingsSaveBar } from "@/components/settings/SettingsSaveBar"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Textarea } from "@/components/ui/textarea"

type YamlScope = "profile" | "global"

export function YamlSettingsTab({
  scope,
  initialYaml,
  isSaving,
  onSave,
}: {
  scope: YamlScope
  initialYaml: string
  isSaving: boolean
  onSave: (scope: YamlScope, yaml: string) => void
}) {
  const [draft, setDraft] = useState(initialYaml)

  const filename = scope === "profile" ? "profile.yaml" : "config.yaml"
  const isDirty = draft !== initialYaml

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault()
        onSave(scope, draft)
      }}
      className="space-y-4"
    >
      <Card>
        <CardHeader>
          <CardTitle className="font-mono text-base">{filename}</CardTitle>
          <CardDescription>
            {scope === "profile"
              ? "Profile-level overrides validated against the ProfileConfig schema and backed up automatically before saving."
              : "Instance-wide configuration validated against the GlobalConfig schema, backed up, and reloaded immediately."}
          </CardDescription>
        </CardHeader>
        <CardContent>
          <Textarea
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            rows={20}
            spellCheck={false}
            className="min-h-96 font-mono text-base leading-relaxed md:text-xs"
          />
        </CardContent>
      </Card>

      <SettingsSaveBar
        isDirty={isDirty}
        isSaving={isSaving}
        onReset={() => setDraft(initialYaml)}
        label={`Save ${filename}`}
      />
    </form>
  )
}
