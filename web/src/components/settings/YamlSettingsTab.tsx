import { FloppyDiskIcon } from "@phosphor-icons/react"
import { useQuery } from "@tanstack/react-query"
import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader } from "@/components/ui/card"
import { Textarea } from "@/components/ui/textarea"
import { api } from "@/lib/api"

type YamlScope = "profile" | "global"

export function YamlSettingsTab({
  isSaving,
  onSave,
}: {
  isSaving: boolean
  onSave: (scope: YamlScope, yaml: string) => void
}) {
  const configQuery = useQuery({
    queryKey: ["config"],
    queryFn: api.getConfig,
  })
  const [profileYaml, setProfileYaml] = useState("")
  const [globalYaml, setGlobalYaml] = useState("")
  const [yamlScope, setYamlScope] = useState<YamlScope>("profile")

  useEffect(() => {
    if (configQuery.data) {
      setProfileYaml(configQuery.data.profile_yaml)
      setGlobalYaml(configQuery.data.global_yaml)
    }
  }, [configQuery.data])

  const currentYaml = yamlScope === "profile" ? profileYaml : globalYaml

  return (
    <Card>
      <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Button
            type="button"
            size="xs"
            variant={yamlScope === "profile" ? "default" : "outline"}
            onClick={() => setYamlScope("profile")}
          >
            profile.yaml
          </Button>
          <Button
            type="button"
            size="xs"
            variant={yamlScope === "global" ? "default" : "outline"}
            onClick={() => setYamlScope("global")}
          >
            config.yaml
          </Button>
        </div>
        <Button size="sm" disabled={isSaving} onClick={() => onSave(yamlScope, currentYaml)}>
          <FloppyDiskIcon className="size-4" />
          <span>Save {yamlScope === "profile" ? "profile.yaml" : "config.yaml"}</span>
        </Button>
      </CardHeader>
      <CardContent>
        <Textarea
          value={currentYaml}
          onChange={(e) =>
            yamlScope === "profile" ? setProfileYaml(e.target.value) : setGlobalYaml(e.target.value)
          }
          rows={18}
          className="min-h-80 font-mono text-base md:text-xs"
        />
      </CardContent>
    </Card>
  )
}
