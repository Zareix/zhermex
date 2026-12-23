import {
  BookOpenIcon,
  CheckIcon,
  FloppyDiskIcon,
  PlusIcon,
  TrashIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { type FormEvent, useEffect, useState } from "react"

import { RevisionHistory } from "@/components/RevisionHistory"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  ResponsiveDialog,
  ResponsiveDialogBody,
  ResponsiveDialogContent,
  ResponsiveDialogDescription,
  ResponsiveDialogFooter,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
  ResponsiveDialogTrigger,
} from "@/components/ui/responsive-dialog"
import { Skeleton } from "@/components/ui/skeleton"
import { Textarea } from "@/components/ui/textarea"
import { ApiClientError, api, type SkillInfo } from "@/lib/api"

export function SkillsPage() {
  const queryClient = useQueryClient()
  const [selectedSlug, setSelectedSlug] = useState<string | null>(null)
  const [editorContent, setEditorContent] = useState("")
  const [dirty, setDirty] = useState(false)
  const [saved, setSaved] = useState(false)
  const [error, setError] = useState<string | null>(null)

  // Create dialog state
  const [createOpen, setCreateOpen] = useState(false)
  const [newSlug, setNewSlug] = useState("")
  const [newDesc, setNewDesc] = useState("")

  const listQuery = useQuery({
    queryKey: ["skills"],
    queryFn: api.listSkills,
  })

  const skills = listQuery.data ?? []

  // Top-level skills first, then one group per category folder.
  const groupedSkills = Object.entries(
    skills.reduce<Record<string, SkillInfo[]>>((groups, skill) => {
      const key = skill.category ?? ""
      ;(groups[key] ??= []).push(skill)
      return groups
    }, {}),
  ).sort(([a], [b]) => (a === "" ? -1 : b === "" ? 1 : a.localeCompare(b)))

  useEffect(() => {
    if (!selectedSlug && skills.length > 0) {
      setSelectedSlug(skills[0].slug)
    }
  }, [skills, selectedSlug])

  const revisionTargetsQuery = useQuery({
    queryKey: ["revision-targets", "skill"],
    queryFn: () => api.listRevisionTargets("skill"),
  })

  const selectedExists = Boolean(selectedSlug && skills.some((s) => s.slug === selectedSlug))
  const deletedSlugs = (revisionTargetsQuery.data ?? []).filter(
    (slug) => !skills.some((s) => s.slug === slug),
  )

  const detailQuery = useQuery({
    queryKey: ["skill", selectedSlug],
    queryFn: () => api.getSkill(selectedSlug!),
    enabled: selectedExists,
  })

  useEffect(() => {
    if (detailQuery.data && !dirty) {
      setEditorContent(detailQuery.data.content)
    }
  }, [detailQuery.data, dirty])

  const saveMutation = useMutation({
    mutationFn: () => api.putSkill(selectedSlug!, editorContent),
    onSuccess: (updated) => {
      setDirty(false)
      setError(null)
      setSaved(true)
      queryClient.setQueryData(["skill", selectedSlug], updated)
      queryClient.invalidateQueries({ queryKey: ["skills"] })
      queryClient.invalidateQueries({ queryKey: ["revisions", "skill", selectedSlug] })
      queryClient.invalidateQueries({ queryKey: ["revision-targets", "skill"] })
      queryClient.invalidateQueries({ queryKey: ["revision-diff"] })
      setTimeout(() => setSaved(false), 2000)
    },
    onError: (err) => {
      setError(err instanceof ApiClientError ? err.message : "Failed to save skill")
    },
  })

  const createMutation = useMutation({
    mutationFn: () => {
      const slug = newSlug.trim().toLowerCase()
      const name = slug.split("/").pop() || slug
      const desc = newDesc.trim() || "Custom Zhermex skill"
      const starter = `---\nname: ${name}\ndescription: ${desc}\n---\n\n# ${name}\n\n## Instructions\n\nDescribe the steps here.\n`
      return api.putSkill(slug, starter)
    },
    onSuccess: (created) => {
      setCreateOpen(false)
      setNewSlug("")
      setNewDesc("")
      setDirty(false)
      setSelectedSlug(created.slug)
      setEditorContent(created.content)
      queryClient.invalidateQueries({ queryKey: ["skills"] })
      queryClient.invalidateQueries({ queryKey: ["revisions", "skill", created.slug] })
      queryClient.invalidateQueries({ queryKey: ["revision-targets", "skill"] })
      queryClient.invalidateQueries({ queryKey: ["revision-diff"] })
    },
    onError: (err) => {
      setError(err instanceof ApiClientError ? err.message : "Failed to create skill")
    },
  })

  const deleteMutation = useMutation({
    mutationFn: (slug: string) => api.deleteSkill(slug),
    onSuccess: (_data, slug) => {
      setEditorContent("")
      setDirty(false)
      queryClient.invalidateQueries({ queryKey: ["skills"] })
      queryClient.invalidateQueries({ queryKey: ["revisions", "skill", slug] })
      queryClient.invalidateQueries({ queryKey: ["revision-targets", "skill"] })
      queryClient.invalidateQueries({ queryKey: ["revision-diff"] })
    },
    onError: (err) => {
      setError(err instanceof ApiClientError ? err.message : "Failed to delete skill")
    },
  })

  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-4 pb-[max(1rem,env(safe-area-inset-bottom))] md:p-6">
      <div className="mx-auto max-w-5xl space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h1 className="text-lg font-semibold tracking-tight md:text-xl">Skills</h1>
            <p className="text-xs text-muted-foreground">
              Reusable procedural knowledge (<code>agentskills.io</code> format). Only names &
              descriptions are indexed in the prompt; full instructions load on demand.
            </p>
          </div>

          <ResponsiveDialog open={createOpen} onOpenChange={setCreateOpen}>
            <ResponsiveDialogTrigger render={<Button size="sm" />}>
              <PlusIcon className="size-4" />
              <span>New skill</span>
            </ResponsiveDialogTrigger>
            <ResponsiveDialogContent>
              <ResponsiveDialogHeader>
                <ResponsiveDialogTitle>Create skill</ResponsiveDialogTitle>
                <ResponsiveDialogDescription>
                  Create a new <code>skills/&lt;category/&gt;&lt;slug&gt;/SKILL.md</code> in the
                  active profile. The category prefix is optional.
                </ResponsiveDialogDescription>
              </ResponsiveDialogHeader>
              <form
                className="flex min-h-0 flex-1 flex-col md:gap-4"
                onSubmit={(e: FormEvent) => {
                  e.preventDefault()
                  createMutation.mutate()
                }}
              >
                <ResponsiveDialogBody className="space-y-3">
                  <div className="space-y-1.5">
                    <Label htmlFor="skill-slug">Slug</Label>
                    <Input
                      id="skill-slug"
                      required
                      value={newSlug}
                      onChange={(e) => setNewSlug(e.target.value)}
                      placeholder="devops/nixos-rebuild"
                    />
                  </div>
                  <div className="space-y-1.5">
                    <Label htmlFor="skill-desc">Description</Label>
                    <Input
                      id="skill-desc"
                      value={newDesc}
                      onChange={(e) => setNewDesc(e.target.value)}
                      placeholder="Safely validate and apply NixOS flake changes"
                    />
                  </div>
                </ResponsiveDialogBody>
                <ResponsiveDialogFooter>
                  <Button type="submit" disabled={!newSlug.trim() || createMutation.isPending}>
                    {createMutation.isPending ? "Creating..." : "Create"}
                  </Button>
                </ResponsiveDialogFooter>
              </form>
            </ResponsiveDialogContent>
          </ResponsiveDialog>
        </div>

        {error && (
          <Alert variant="destructive">
            <WarningCircleIcon className="size-4" />
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        )}

        {listQuery.isLoading ? (
          <Skeleton className="h-72 w-full rounded-xl" />
        ) : skills.length === 0 && deletedSlugs.length === 0 ? (
          <Card>
            <CardContent className="py-10">
              <Empty className="border-0">
                <EmptyHeader>
                  <EmptyMedia variant="icon">
                    <BookOpenIcon className="size-5" />
                  </EmptyMedia>
                  <EmptyTitle>No skills yet</EmptyTitle>
                  <EmptyDescription>
                    Create a skill here or ask Zhermex to save reusable workflows using{" "}
                    <code>skill_manage</code>.
                  </EmptyDescription>
                </EmptyHeader>
              </Empty>
            </CardContent>
          </Card>
        ) : (
          <div className="grid gap-4 md:grid-cols-[240px_1fr]">
            <div className="space-y-3">
              {groupedSkills.map(([category, items]) => (
                <div key={category || "_root"} className="space-y-1.5">
                  {category && (
                    <div className="px-1 text-[11px] font-medium tracking-wide text-muted-foreground uppercase">
                      {category}
                    </div>
                  )}
                  {items.map((skill) => {
                    const active = skill.slug === selectedSlug
                    return (
                      <button
                        key={skill.slug}
                        type="button"
                        onClick={() => {
                          setSelectedSlug(skill.slug)
                          setDirty(false)
                          setSaved(false)
                        }}
                        className={`w-full rounded-lg border px-3 py-2.5 text-left transition-colors ${
                          active
                            ? "border-primary/50 bg-accent text-accent-foreground"
                            : "border-border bg-card hover:bg-muted/50"
                        }`}
                      >
                        <div className="truncate font-mono text-xs font-medium">
                          {skill.slug.split("/").pop()}
                        </div>
                        {skill.description && (
                          <div className="mt-0.5 line-clamp-2 text-[11px] text-muted-foreground">
                            {skill.description}
                          </div>
                        )}
                      </button>
                    )
                  })}
                </div>
              ))}
              {deletedSlugs.length > 0 && (
                <div className="space-y-1.5">
                  <div className="px-1 text-[11px] font-medium tracking-wide text-muted-foreground uppercase">
                    Deleted · recoverable
                  </div>
                  {deletedSlugs.map((slug) => {
                    const active = slug === selectedSlug
                    return (
                      <button
                        key={slug}
                        type="button"
                        onClick={() => {
                          setSelectedSlug(slug)
                          setDirty(false)
                          setSaved(false)
                        }}
                        className={`w-full rounded-lg border px-3 py-2.5 text-left transition-colors ${
                          active
                            ? "border-destructive/40 bg-destructive/10 text-foreground"
                            : "border-border bg-card hover:bg-muted/50"
                        }`}
                      >
                        <div className="truncate font-mono text-xs font-medium line-through decoration-muted-foreground/60">
                          {slug}
                        </div>
                        <div className="mt-0.5 text-[11px] text-muted-foreground">
                          Restore from history
                        </div>
                      </button>
                    )
                  })}
                </div>
              )}
            </div>

            {selectedSlug && selectedExists && (
              <div className="space-y-4">
                <Card>
                  <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-2">
                    <div>
                      <CardTitle className="font-mono text-sm">{selectedSlug}/SKILL.md</CardTitle>
                      <CardDescription className="mt-1 flex flex-wrap gap-1">
                        {(detailQuery.data?.files ?? []).map((f) => (
                          <Badge key={f} variant="outline" className="font-mono text-[10px]">
                            {f}
                          </Badge>
                        ))}
                      </CardDescription>
                    </div>
                    <div className="flex items-center gap-1.5">
                      <Button
                        size="sm"
                        disabled={!dirty || saveMutation.isPending}
                        onClick={() => saveMutation.mutate()}
                      >
                        {saved ? (
                          <>
                            <CheckIcon className="size-4" />
                            <span>Saved</span>
                          </>
                        ) : (
                          <>
                            <FloppyDiskIcon className="size-4" />
                            <span>Save</span>
                          </>
                        )}
                      </Button>
                      <Button
                        variant="ghost"
                        size="icon-sm"
                        title="Delete skill"
                        disabled={deleteMutation.isPending}
                        onClick={() => {
                          if (!window.confirm(`Supprimer la skill « ${selectedSlug} » ?`)) return
                          deleteMutation.mutate(selectedSlug)
                        }}
                      >
                        <TrashIcon className="size-4 text-muted-foreground hover:text-destructive" />
                      </Button>
                    </div>
                  </CardHeader>
                  <CardContent>
                    <Textarea
                      value={editorContent}
                      onChange={(e) => {
                        setEditorContent(e.target.value)
                        setDirty(true)
                        setSaved(false)
                      }}
                      rows={18}
                      className="min-h-80 font-mono text-base md:text-xs"
                    />
                  </CardContent>
                </Card>
                <RevisionHistory
                  kind="skill"
                  target={selectedSlug}
                  onRestored={() => {
                    setDirty(false)
                    setError(null)
                    queryClient.invalidateQueries({ queryKey: ["skills"] })
                    queryClient.invalidateQueries({ queryKey: ["skill", selectedSlug] })
                    queryClient.invalidateQueries({
                      queryKey: ["revisions", "skill", selectedSlug],
                    })
                    queryClient.invalidateQueries({ queryKey: ["revision-targets", "skill"] })
                  }}
                />
              </div>
            )}

            {selectedSlug && !selectedExists && (
              <div className="space-y-4">
                <Card>
                  <CardHeader>
                    <CardTitle className="font-mono text-sm">{selectedSlug}/SKILL.md</CardTitle>
                    <CardDescription>
                      This skill is currently deleted. Restore one of its previous revisions below
                      to bring it back with all companion files.
                    </CardDescription>
                  </CardHeader>
                </Card>
                <RevisionHistory
                  kind="skill"
                  target={selectedSlug}
                  onRestored={() => {
                    setDirty(false)
                    setError(null)
                    queryClient.invalidateQueries({ queryKey: ["skills"] })
                    queryClient.invalidateQueries({ queryKey: ["skill", selectedSlug] })
                    queryClient.invalidateQueries({
                      queryKey: ["revisions", "skill", selectedSlug],
                    })
                    queryClient.invalidateQueries({ queryKey: ["revision-targets", "skill"] })
                  }}
                />
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  )
}
