import { BrainIcon } from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import { useState } from "react"

import { PromptComposer } from "@/components/chat/PromptComposer"
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty"
import { ApiClientError, api } from "@/lib/api"

export function NewChatPage() {
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const [draft, setDraft] = useState("")
  const [overrideModel, setOverrideModel] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  const configQuery = useQuery({
    queryKey: ["config"],
    queryFn: api.getConfig,
    staleTime: 60_000,
  })

  const defaultProvider = configQuery.data?.profile.model.provider ?? ""
  const defaultModel = configQuery.data?.profile.model.name ?? ""
  const selectedModel = overrideModel ?? defaultModel

  const startMutation = useMutation({
    mutationFn: async (prompt: string) => {
      const modelForSession =
        overrideModel && overrideModel !== defaultModel ? overrideModel : undefined
      const session = await api.createSession(undefined, modelForSession)
      try {
        await api.sendMessage(session.id, prompt)
      } catch (err) {
        // Do not leave an empty "New chat" session behind if the first send fails.
        void api.deleteSession(session.id).catch(() => {})
        throw err
      }
      return session
    },
    onSuccess: (session) => {
      setDraft("")
      setOverrideModel(null)
      setError(null)
      queryClient.invalidateQueries({ queryKey: ["sessions"] })
      navigate({ to: "/sessions/$sessionId", params: { sessionId: session.id } })
    },
    onError: (err) => {
      setError(err instanceof ApiClientError ? err.message : "Failed to start chat")
    },
  })

  const submit = () => {
    const trimmed = draft.trim()
    if (!trimmed || startMutation.isPending) return
    startMutation.mutate(trimmed)
  }

  return (
    <div className="flex h-full min-h-0 flex-1 flex-col justify-between overflow-hidden">
      <div className="flex min-h-0 flex-1 items-center justify-center px-4">
        <Empty className="border-0">
          <EmptyHeader>
            <EmptyMedia variant="icon" className="size-12 rounded-xl bg-primary/15 text-primary">
              <BrainIcon className="size-6" weight="duotone" />
            </EmptyMedia>
            <EmptyTitle className="text-lg">Zhermex</EmptyTitle>
            <EmptyDescription>
              Ask anything. Runs execute asynchronously on the server with full access to your
              tools, memory, and skills.
            </EmptyDescription>
          </EmptyHeader>
        </Empty>
      </div>

      <PromptComposer
        value={draft}
        onChange={setDraft}
        onSubmit={submit}
        isSubmitting={startMutation.isPending}
        error={error}
        provider={defaultProvider}
        selectedModel={selectedModel}
        defaultModel={defaultModel}
        onSelectModel={(next) => setOverrideModel(next === defaultModel ? null : next)}
      />
    </div>
  )
}
