import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import { useState } from "react"

import { PromptComposer } from "@/components/chat/PromptComposer"
import { ProfileBotAvatar } from "@/components/ProfileBotAvatar"
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from "@/components/ui/empty"
import { ApiClientError, api } from "@/lib/api"
import { useActiveProfile } from "@/lib/useProfiles"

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

  // Same keys as ChatProfileSelector / ProfileSwitcher: the empty chat greets
  // with the active profile's bot.
  const activeProfile = useActiveProfile()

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
            {activeProfile && (
              <ProfileBotAvatar
                profile={activeProfile}
                size={72}
                title={`Profil ${activeProfile.slug}`}
                className="mb-2"
              />
            )}
            <EmptyTitle className="font-display text-4xl font-semibold tracking-wide">
              Zhermex
            </EmptyTitle>
            <EmptyDescription>
              Ask anything and <span className="font-display">zhermex</span> will get it done.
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
