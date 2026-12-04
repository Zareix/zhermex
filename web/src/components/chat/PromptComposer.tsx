import { ArrowUpIcon, StopIcon, WarningCircleIcon } from "@phosphor-icons/react"
import { type FormEvent, type KeyboardEvent, type ReactNode } from "react"

import { ChatProfileSelector } from "@/components/ChatProfileSelector"
import { ChatModelSelector } from "@/components/ModelSelector"
import { Alert, AlertDescription } from "@/components/ui/alert"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupText,
  InputGroupTextarea,
} from "@/components/ui/input-group"
import { Kbd } from "@/components/ui/kbd"

export interface PromptComposerProps {
  value: string
  onChange: (value: string) => void
  onSubmit: () => void
  onQueue?: () => void
  onStop?: () => void
  isRunning?: boolean
  isSubmitting?: boolean
  isSteering?: boolean
  error?: string | null
  placeholder?: string
  provider?: string
  selectedModel?: string
  defaultModel?: string
  onSelectModel?: (modelId: string) => void
  /** Extra control next to the send button (session info, …). */
  info?: ReactNode
}

export function PromptComposer({
  value,
  onChange,
  onSubmit,
  onQueue,
  onStop,
  isRunning = false,
  isSubmitting = false,
  isSteering = false,
  error,
  placeholder = "Message Zhermex...",
  provider = "",
  selectedModel = "",
  defaultModel = "",
  onSelectModel,
  info,
}: PromptComposerProps) {
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault()
      if (e.metaKey || e.ctrlKey) {
        if (onQueue) {
          onQueue()
        } else {
          onSubmit()
        }
      } else {
        onSubmit()
      }
    }
  }

  const isMac = navigator.platform.startsWith("Mac")

  return (
    <div className="shrink-0 px-4 pt-2 pb-[max(1rem,env(safe-area-inset-bottom))] md:px-6 md:pb-5">
      <div className="mx-auto w-full max-w-3xl">
        {error && (
          <Alert variant="destructive" className="mb-2.5">
            <WarningCircleIcon className="size-4" />
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        )}
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault()
            onSubmit()
          }}
        >
          <InputGroup className="bg-card shadow-xs">
            <InputGroupTextarea
              value={value}
              onChange={(e) => onChange(e.target.value)}
              onKeyDown={onKeyDown}
              placeholder={
                isSteering ? "Steering..." : isRunning ? "Steer the agent..." : placeholder
              }
              className="max-h-40 min-h-12 px-3 pt-2.5 pb-1"
            />
            <InputGroupAddon align="block-end" className="justify-between gap-2 pt-1 pb-2">
              <div className="flex min-w-0 items-center gap-2">
                <ChatProfileSelector />
                {onSelectModel && (selectedModel || defaultModel) && (
                  <ChatModelSelector
                    provider={provider}
                    value={selectedModel || defaultModel}
                    defaultModel={defaultModel}
                    onChange={onSelectModel}
                    disabled={isRunning}
                  />
                )}
                <InputGroupText className="hidden items-center gap-1 sm:inline">
                  <Kbd>Enter</Kbd> to send{" "}
                  {onQueue ? (
                    <>
                      · <Kbd>{isMac ? "Cmd" : "Ctrl"}</Kbd>
                      <Kbd>Enter</Kbd> to queue
                    </>
                  ) : (
                    <>
                      · <Kbd>Shift</Kbd>
                      <Kbd>Enter</Kbd> for newline
                    </>
                  )}
                </InputGroupText>
              </div>
              <div className="ml-auto flex items-center gap-1.5">
                {info}
                {isRunning && onStop && (
                  <InputGroupButton
                    type="button"
                    variant="destructive"
                    size="icon-sm"
                    className="rounded-full"
                    title="Stop generation"
                    aria-label="Stop generation"
                    onClick={onStop}
                  >
                    <StopIcon className="size-4" weight="fill" />
                  </InputGroupButton>
                )}
                {(!isRunning || value.trim()) && (
                  <InputGroupButton
                    type="submit"
                    variant="default"
                    size="icon-sm"
                    className="rounded-full"
                    disabled={!value.trim() || isSubmitting}
                    title={isRunning ? "Steer now" : "Send message"}
                    aria-label={isRunning ? "Steer now" : "Send message"}
                  >
                    <ArrowUpIcon className="size-4" weight="bold" />
                  </InputGroupButton>
                )}
              </div>
            </InputGroupAddon>
          </InputGroup>
        </form>
      </div>
    </div>
  )
}
