import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import { useState } from "react"

import { PromptComposer } from "@/components/chat/PromptComposer"
import { useDraftAttachments } from "@/components/chat/useDraftAttachments"
import { useProviderModels } from "@/components/ModelSelector"
import { ProfileBotAvatar } from "@/components/ProfileBotAvatar"
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from "@/components/ui/empty"
import { ApiClientError, api } from "@/lib/api"
import { useNewChatAvatarInteractive } from "@/lib/preferences"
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

  // Vision capability of the selected model (same query as ChatModelSelector).
  const modelsQuery = useProviderModels(defaultProvider)
  const supportsVision =
    modelsQuery.data?.supported && selectedModel
      ? (modelsQuery.data.models.find((m) => m.id === selectedModel)?.supports_vision ?? null)
      : null

  const attachments = useDraftAttachments({
    limits: configQuery.data?.global.uploads,
    supportsVision,
    hasVisionFallback: Boolean(configQuery.data?.profile.vision_model),
  })

  // Same keys as ChatProfileSelector / ProfileSwitcher: the empty chat greets
  // with the active profile's bot.
  const activeProfile = useActiveProfile()
  const [avatarInteractive] = useNewChatAvatarInteractive()

  const startMutation = useMutation({
    mutationFn: async (parts: ReturnType<typeof attachments.buildParts>) => {
      const modelForSession =
        overrideModel && overrideModel !== defaultModel ? overrideModel : undefined
      const session = await api.createSession(undefined, modelForSession)
      try {
        await api.sendMessage(session.id, { parts })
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
      attachments.clear()
      setError(null)
      queryClient.invalidateQueries({ queryKey: ["sessions"] })
      navigate({ to: "/sessions/$sessionId", params: { sessionId: session.id } })
    },
    onError: (err) => {
      setError(err instanceof ApiClientError ? err.message : "Failed to start chat")
    },
  })

  const submit = () => {
    if ((!draft.trim() && attachments.readyCount === 0) || startMutation.isPending) return
    startMutation.mutate(attachments.buildParts(draft))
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
                interactive={avatarInteractive}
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
        attachments={attachments.items}
        onAddFiles={attachments.addFiles}
        onRemoveAttachment={attachments.remove}
        isUploadingAttachments={attachments.isUploading}
        attachmentError={attachments.error}
        visionSupported={supportsVision}
        hasVisionFallback={Boolean(configQuery.data?.profile.vision_model)}
      />
    </div>
  )
}
