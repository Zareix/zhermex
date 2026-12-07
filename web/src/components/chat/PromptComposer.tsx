import {
  ArrowUpIcon,
  FileIcon,
  PaperclipIcon,
  StopIcon,
  WarningCircleIcon,
  XIcon,
} from "@phosphor-icons/react"
import {
  type ClipboardEvent,
  type DragEvent,
  type FormEvent,
  type KeyboardEvent,
  type ReactNode,
  memo,
  useRef,
  useState,
} from "react"

import { ChatProfileSelector } from "@/components/ChatProfileSelector"
import { ChatModelSelector } from "@/components/ModelSelector"
import { Alert, AlertDescription } from "@/components/ui/alert"
import {
  Attachment,
  AttachmentAction,
  AttachmentActions,
  AttachmentContent,
  AttachmentDescription,
  AttachmentGroup,
  AttachmentMedia,
  AttachmentTitle,
} from "@/components/ui/attachment"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupText,
  InputGroupTextarea,
} from "@/components/ui/input-group"
import { Kbd } from "@/components/ui/kbd"

import { formatBytes, type DraftAttachment } from "./useDraftAttachments"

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
  /** Draft attachments (uploads in progress / ready / failed). */
  attachments?: DraftAttachment[]
  onAddFiles?: (files: File[]) => void
  onRemoveAttachment?: (localId: string) => void
  isUploadingAttachments?: boolean
  attachmentError?: string | null
  /** Whether the active model accepts image inputs; null when unknown. */
  visionSupported?: boolean | null
  /** Profile has a vision_model fallback: images are routed through it. */
  hasVisionFallback?: boolean
}

function attachmentState(item: DraftAttachment): "uploading" | "error" | "done" {
  return item.status === "uploading" ? "uploading" : item.status === "error" ? "error" : "done"
}

function PromptComposerInner({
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
  attachments,
  onAddFiles,
  onRemoveAttachment,
  isUploadingAttachments = false,
  attachmentError,
  visionSupported,
  hasVisionFallback = false,
}: PromptComposerProps) {
  const fileInputRef = useRef<HTMLInputElement>(null)
  const [dragOver, setDragOver] = useState(false)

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

  const readyCount = attachments?.filter((it) => it.status === "ready").length ?? 0
  const hasContent = value.trim().length > 0 || readyCount > 0

  const onPaste = (e: ClipboardEvent<HTMLTextAreaElement>) => {
    if (!onAddFiles) return
    const fromFiles = Array.from(e.clipboardData.files)
    const files =
      fromFiles.length > 0
        ? fromFiles
        : Array.from(e.clipboardData.items)
            .filter((item) => item.kind === "file")
            .map((item) => item.getAsFile())
            .filter((file): file is File => file !== null)
    if (files.length === 0) return
    const hasImage = files.some((f) => f.type.startsWith("image/"))
    const text = e.clipboardData.getData("text/plain")
    // Screenshots / Finder files: always attach. Rich copies with text still paste text.
    if (hasImage || !text) {
      e.preventDefault()
      onAddFiles(files)
    }
  }

  const hasDragFiles = (e: DragEvent) => Array.from(e.dataTransfer.types).includes("Files")

  const onDrop = (e: DragEvent) => {
    setDragOver(false)
    if (!onAddFiles) return
    const files = Array.from(e.dataTransfer.files)
    if (files.length > 0) {
      e.preventDefault()
      onAddFiles(files)
    }
  }

  const isMac = navigator.platform.startsWith("Mac")

  return (
    <div className="shrink-0 px-4 pt-2 pb-[max(1rem,env(safe-area-inset-bottom))] md:px-6 md:pb-5">
      <div className="mx-auto w-full max-w-3xl">
        {(error || attachmentError) && (
          <Alert variant="destructive" className="mb-2.5">
            <WarningCircleIcon className="size-4" />
            <AlertDescription>{error || attachmentError}</AlertDescription>
          </Alert>
        )}
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault()
            onSubmit()
          }}
        >
          <InputGroup
            className={`bg-card shadow-xs transition-[box-shadow,border-color] ${
              dragOver ? "border-primary/50 ring-2 ring-primary/40" : ""
            }`}
            onDragEnter={(e) => hasDragFiles(e) && setDragOver(true)}
            onDragOver={(e) => {
              if (hasDragFiles(e)) {
                e.preventDefault()
                setDragOver(true)
              }
            }}
            onDragLeave={(e) => {
              if (!e.currentTarget.contains(e.relatedTarget as Node)) setDragOver(false)
            }}
            onDrop={onDrop}
          >
            {attachments && attachments.length > 0 && (
              <InputGroupAddon align="block-start" className="cursor-default overflow-x-auto">
                <AttachmentGroup className="w-full py-0.5">
                  {attachments.map((item) => (
                    <Attachment
                      key={item.localId}
                      size="sm"
                      state={attachmentState(item)}
                      className="max-w-56"
                    >
                      <AttachmentMedia variant={item.isImage ? "image" : "icon"}>
                        {item.isImage && item.previewUrl ? (
                          <img src={item.previewUrl} alt={item.filename} />
                        ) : (
                          <FileIcon weight="duotone" />
                        )}
                      </AttachmentMedia>
                      <AttachmentContent>
                        <AttachmentTitle>{item.filename}</AttachmentTitle>
                        <AttachmentDescription>
                          {item.status === "uploading"
                            ? "Uploading..."
                            : item.status === "error"
                              ? (item.error ?? "Upload failed")
                              : formatBytes(item.sizeBytes)}
                        </AttachmentDescription>
                      </AttachmentContent>
                      <AttachmentActions>
                        <AttachmentAction
                          variant="ghost"
                          size="icon-xs"
                          aria-label="Remove attachment"
                          title="Remove attachment"
                          onClick={() => onRemoveAttachment?.(item.localId)}
                        >
                          <XIcon />
                        </AttachmentAction>
                      </AttachmentActions>
                    </Attachment>
                  ))}
                </AttachmentGroup>
              </InputGroupAddon>
            )}
            <InputGroupTextarea
              value={value}
              onChange={(e) => onChange(e.target.value)}
              onKeyDown={onKeyDown}
              onPaste={onPaste}
              placeholder={
                isSteering ? "Steering..." : isRunning ? "Steer the agent..." : placeholder
              }
              className="max-h-40 min-h-12 px-3 pt-2.5 pb-1"
            />
            <InputGroupAddon align="block-end" className="justify-between gap-2 pt-1 pb-2">
              <div className="flex min-w-0 items-center gap-1">
                <InputGroupButton
                  type="button"
                  size="icon-sm"
                  variant="ghost"
                  className="shrink-0 rounded-full"
                  title={
                    visionSupported === false && !hasVisionFallback
                      ? "Attach files (this model does not accept images)"
                      : "Attach files"
                  }
                  aria-label="Attach files"
                  onClick={() => fileInputRef.current?.click()}
                >
                  <PaperclipIcon className="size-4" />
                </InputGroupButton>
                <input
                  ref={fileInputRef}
                  type="file"
                  multiple
                  className="hidden"
                  onChange={(e) => {
                    const files = Array.from(e.target.files ?? [])
                    if (files.length > 0) onAddFiles?.(files)
                    // Allow re-picking the same file.
                    e.target.value = ""
                  }}
                />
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
                </div>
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
                {(!isRunning || hasContent) && (
                  <InputGroupButton
                    type="submit"
                    variant="default"
                    size="icon-sm"
                    className="rounded-full"
                    disabled={!hasContent || isUploadingAttachments || isSubmitting}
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

export const PromptComposer = memo(PromptComposerInner)
