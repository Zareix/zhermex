import { CheckIcon, FloppyDiskIcon, WarningCircleIcon } from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useEffect, useState } from "react"

import { RevisionHistory } from "@/components/RevisionHistory"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Progress } from "@/components/ui/progress"
import { Skeleton } from "@/components/ui/skeleton"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { Textarea } from "@/components/ui/textarea"
import { ApiClientError, type MemoryTarget, api } from "@/lib/api"

const TARGETS: { id: MemoryTarget; label: string; file: string; description: string }[] = [
  {
    id: "memory",
    label: "Memory",
    file: "MEMORY.md",
    description:
      "Long-term facts, project context, and lessons curated by the agent. Injected into every session prompt.",
  },
  {
    id: "user",
    label: "User",
    file: "USER.md",
    description:
      "Personal preferences, environment details, and working conventions. Injected into every session prompt.",
  },
  {
    id: "soul",
    label: "Soul",
    file: "SOUL.md",
    description: "Core persona, tone, and behavioral directives for the active profile.",
  },
]

function MemoryEditor({ id: target, file, description }: (typeof TARGETS)[number]) {
  const queryClient = useQueryClient()
  const [content, setContent] = useState("")
  const [dirty, setDirty] = useState(false)
  const [savedToast, setSavedToast] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const query = useQuery({
    queryKey: ["memory", target],
    queryFn: () => api.getMemory(target),
  })

  useEffect(() => {
    if (query.data && !dirty) {
      setContent(query.data.content)
    }
  }, [query.data, dirty])

  const saveMutation = useMutation({
    mutationFn: () => api.putMemory(target, content),
    onSuccess: (updated) => {
      setDirty(false)
      setError(null)
      setSavedToast(true)
      queryClient.setQueryData(["memory", target], updated)
      queryClient.invalidateQueries({ queryKey: ["revisions", "memory", target] })
      queryClient.invalidateQueries({ queryKey: ["revision-diff"] })
      setTimeout(() => setSavedToast(false), 2000)
    },
    onError: (err) => {
      setError(err instanceof ApiClientError ? err.message : "Failed to save")
    },
  })

  if (query.isLoading) {
    return <Skeleton className="h-80 w-full rounded-xl" />
  }

  const recommendedChars = query.data?.recommended_chars ?? 12_000
  const currentChars = content.length
  const pct = Math.min(100, Math.round((currentChars / recommendedChars) * 100))
  const overRecommended = currentChars > recommendedChars

  return (
    <div className="space-y-4">
      <Card>
        <CardHeader className="gap-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <CardTitle className="font-mono text-sm">{file}</CardTitle>
              <CardDescription className="mt-1">{description}</CardDescription>
            </div>
            <Button
              size="sm"
              disabled={!dirty || saveMutation.isPending}
              onClick={() => saveMutation.mutate()}
            >
              {savedToast ? (
                <>
                  <CheckIcon className="size-4" />
                  <span>Saved</span>
                </>
              ) : (
                <>
                  <FloppyDiskIcon className="size-4" />
                  <span>{saveMutation.isPending ? "Saving..." : "Save"}</span>
                </>
              )}
            </Button>
          </div>

          <div className="space-y-1.5 pt-2">
            <div className="flex items-center justify-between text-xs text-muted-foreground">
              <span>Recommended size</span>
              <span
                className={
                  overRecommended ? "font-mono text-amber-600 dark:text-amber-400" : "font-mono"
                }
              >
                {currentChars.toLocaleString()} / {recommendedChars.toLocaleString()} chars ({pct}%)
              </span>
            </div>
            <Progress value={pct} />
          </div>
        </CardHeader>

        <CardContent className="space-y-3">
          {overRecommended && (
            <Alert>
              <WarningCircleIcon className="size-4 text-amber-600 dark:text-amber-400" />
              <AlertDescription>
                This file exceeds the recommended {recommendedChars.toLocaleString()} characters.
                You can still save freely, though larger files use more prompt tokens on every turn.
              </AlertDescription>
            </Alert>
          )}
          {error && (
            <Alert variant="destructive">
              <WarningCircleIcon className="size-4" />
              <AlertDescription>{error}</AlertDescription>
            </Alert>
          )}
          <Textarea
            value={content}
            onChange={(e) => {
              setContent(e.target.value)
              setDirty(true)
              setSavedToast(false)
            }}
            rows={18}
            className="min-h-80 font-mono text-base md:text-xs"
            placeholder={`Write ${file} content...`}
          />
        </CardContent>
      </Card>
      <RevisionHistory
        kind="memory"
        target={target}
        onRestored={() => {
          setDirty(false)
          setError(null)
          queryClient.invalidateQueries({ queryKey: ["memory", target] })
        }}
      />
    </div>
  )
}

export function MemoryPage() {
  const [activeTab, setActiveTab] = useState<MemoryTarget>("memory")

  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-4 pb-[max(1rem,env(safe-area-inset-bottom))] md:p-6">
      <div className="mx-auto max-w-4xl space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h1 className="text-lg font-semibold tracking-tight md:text-xl">Memory & Soul</h1>
            <p className="text-xs text-muted-foreground">
              Persistent Markdown files automatically injected into the system prompt and editable
              by the agent.
            </p>
          </div>
          <Badge variant="outline" className="font-mono text-[10px]">
            MarkdownMemoryStore
          </Badge>
        </div>

        <Tabs value={activeTab} onValueChange={(v) => setActiveTab(v as MemoryTarget)}>
          <TabsList>
            {TARGETS.map((t) => (
              <TabsTrigger key={t.id} value={t.id}>
                {t.label}
              </TabsTrigger>
            ))}
          </TabsList>
          {TARGETS.map((t) => (
            <TabsContent key={t.id} value={t.id} className="mt-3">
              <MemoryEditor {...t} />
            </TabsContent>
          ))}
        </Tabs>
      </div>
    </div>
  )
}
