import {
  ArrowUpIcon,
  BookOpenIcon,
  FileIcon,
  PaperclipIcon,
  StopIcon,
  WarningCircleIcon,
  XIcon,
} from "@phosphor-icons/react"
import { useQuery } from "@tanstack/react-query"
import {
  type ClipboardEvent,
  type DragEvent,
  type FormEvent,
  type KeyboardEvent,
  type ReactNode,
  memo,
  useEffect,
  useId,
  useMemo,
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
import { Badge } from "@/components/ui/badge"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupText,
  InputGroupTextarea,
} from "@/components/ui/input-group"
import { Kbd } from "@/components/ui/kbd"
import { api, type SkillInfo } from "@/lib/api"

import {
  applySlashSkillSelection,
  detectSlashSkillToken,
  filterSkillsForSlash,
} from "./skillSlashAutocomplete"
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
  const textareaRef = useRef<HTMLTextAreaElement>(null)
  const optionRefs = useRef<Array<HTMLButtonElement | null>>([])
  const listboxId = useId()
  const [dragOver, setDragOver] = useState(false)
  const [caret, setCaret] = useState<number | null>(null)
  const [activeIndex, setActiveIndex] = useState(0)
  const [dismissedKey, setDismissedKey] = useState<string | null>(null)

  const skillsQuery = useQuery({
    queryKey: ["skills"],
    queryFn: api.listSkills,
    staleTime: 30_000,
  })
  const skills = skillsQuery.data ?? []

  const effectiveCaret = caret === null ? value.length : Math.min(caret, value.length)
  const slashToken = useMemo(
    () => detectSlashSkillToken(value, effectiveCaret),
    [value, effectiveCaret],
  )
  const tokenKey = slashToken ? `${slashToken.start}:${slashToken.query}` : null

  const filteredSkills = useMemo(() => {
    if (!slashToken) return []
    return filterSkillsForSlash(skills, slashToken.query)
  }, [skills, slashToken])

  const isMenuOpen = Boolean(slashToken && filteredSkills.length > 0 && dismissedKey !== tokenKey)
  const clampedActiveIndex =
    filteredSkills.length > 0 ? Math.min(activeIndex, filteredSkills.length - 1) : 0

  useEffect(() => {
    setActiveIndex(0)
  }, [tokenKey])

  useEffect(() => {
    if (!tokenKey) {
      setDismissedKey(null)
    }
  }, [tokenKey])

  useEffect(() => {
    if (!isMenuOpen) return
    optionRefs.current[clampedActiveIndex]?.scrollIntoView({ block: "nearest" })
  }, [isMenuOpen, clampedActiveIndex])

  const selectSkill = (skill: SkillInfo) => {
    if (!slashToken) return
    const next = applySlashSkillSelection(value, slashToken, skill.slug)
    onChange(next.value)
    setCaret(next.caret)
    setDismissedKey(null)
    requestAnimationFrame(() => {
      const el = textareaRef.current
      if (!el) return
      el.focus()
      el.setSelectionRange(next.caret, next.caret)
    })
  }

  const syncCaretFromTarget = (el: HTMLTextAreaElement) => {
    setCaret(el.selectionStart)
  }

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.nativeEvent.isComposing) return

    if (isMenuOpen) {
      if (e.key === "ArrowDown") {
        e.preventDefault()
        setActiveIndex((prev) => (prev + 1) % filteredSkills.length)
        return
      }
      if (e.key === "ArrowUp") {
        e.preventDefault()
        setActiveIndex((prev) => (prev - 1 + filteredSkills.length) % filteredSkills.length)
        return
      }
      if (e.key === "Escape") {
        e.preventDefault()
        setDismissedKey(tokenKey)
        return
      }
      if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey && !e.metaKey && !e.ctrlKey)) {
        e.preventDefault()
        selectSkill(filteredSkills[clampedActiveIndex])
        return
      }
    }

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
          className="relative"
          onSubmit={(e: FormEvent) => {
            e.preventDefault()
            onSubmit()
          }}
        >
          {isMenuOpen && (
            <div
              className="absolute right-0 bottom-full left-0 z-50 mb-1.5 overflow-hidden rounded-xl border border-border bg-popover text-popover-foreground shadow-lg"
              data-slot="skill-slash-menu"
            >
              <div className="flex items-center justify-between border-b border-border/70 px-3 py-1.5 text-xs text-muted-foreground">
                <span className="flex items-center gap-1.5 font-medium">
                  <BookOpenIcon className="size-3.5" weight="duotone" />
                  Skills
                </span>
                <span className="hidden items-center gap-1 sm:inline-flex">
                  <Kbd>↑↓</Kbd> navigate · <Kbd>Tab</Kbd> / <Kbd>Enter</Kbd> insert · <Kbd>Esc</Kbd>{" "}
                  close
                </span>
              </div>
              <div
                id={listboxId}
                role="listbox"
                aria-label="Available skills"
                className="max-h-60 overflow-y-auto p-1"
              >
                {filteredSkills.map((skill, idx) => {
                  const isActive = idx === clampedActiveIndex
                  const shortSlug = skill.slug.split("/").pop() ?? skill.slug
                  const showTitle =
                    skill.name.trim().length > 0 &&
                    skill.name.trim().toLowerCase() !== shortSlug.toLowerCase()
                  return (
                    <button
                      key={skill.slug}
                      ref={(node) => {
                        optionRefs.current[idx] = node
                      }}
                      id={`${listboxId}-option-${idx}`}
                      type="button"
                      role="option"
                      aria-selected={isActive}
                      onMouseDown={(e) => e.preventDefault()}
                      onMouseEnter={() => setActiveIndex(idx)}
                      onClick={() => selectSkill(skill)}
                      className={`flex w-full flex-col gap-0.5 rounded-lg px-2.5 py-2 text-left transition-colors ${
                        isActive
                          ? "bg-accent text-accent-foreground"
                          : "text-popover-foreground hover:bg-accent/60"
                      }`}
                    >
                      <div className="flex min-w-0 items-center gap-2">
                        <span className="truncate font-mono text-xs font-medium">
                          /{skill.slug}
                        </span>
                        {skill.category && (
                          <Badge variant="secondary" className="shrink-0 px-1.5 py-0 text-[10px]">
                            {skill.category}
                          </Badge>
                        )}
                        {showTitle && (
                          <span className="truncate text-xs text-muted-foreground">
                            {skill.name}
                          </span>
                        )}
                      </div>
                      {skill.description && (
                        <span className="line-clamp-1 text-xs text-muted-foreground">
                          {skill.description}
                        </span>
                      )}
                    </button>
                  )
                })}
              </div>
            </div>
          )}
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
              ref={textareaRef}
              value={value}
              onChange={(e) => {
                onChange(e.target.value)
                syncCaretFromTarget(e.target)
              }}
              onClick={(e) => syncCaretFromTarget(e.currentTarget)}
              onKeyUp={(e) => syncCaretFromTarget(e.currentTarget)}
              onSelect={(e) => syncCaretFromTarget(e.currentTarget)}
              onKeyDown={onKeyDown}
              onPaste={onPaste}
              role="combobox"
              aria-autocomplete="list"
              aria-expanded={isMenuOpen}
              aria-controls={isMenuOpen ? listboxId : undefined}
              aria-activedescendant={
                isMenuOpen ? `${listboxId}-option-${clampedActiveIndex}` : undefined
              }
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
