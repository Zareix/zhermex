import { useCallback, useEffect, useMemo, useRef, useState } from "react"

import {
  type AttachmentRecord,
  type ContentPart,
  type UploadsConfig,
  DEFAULT_UPLOADS_CONFIG,
  api,
} from "@/lib/api"

export interface DraftAttachment {
  localId: string
  file: File
  filename: string
  mimeType: string
  sizeBytes: number
  isImage: boolean
  previewUrl?: string
  status: "uploading" | "ready" | "error"
  record?: AttachmentRecord
  error?: string
}

/** Human-readable byte size ("1.5 MB", "642 KB", "12 B"). */
export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  const units = ["KB", "MB", "GB"]
  let value = bytes
  let unit = -1
  do {
    value /= 1024
    unit++
  } while (value >= 1024 && unit < units.length - 1)
  return `${value >= 100 ? Math.round(value) : value.toFixed(1)} ${units[unit]}`
}

export function isImageFile(file: { type: string }): boolean {
  return file.type.startsWith("image/")
}

const SAFE_IMAGE_MIMES = new Set(["image/png", "image/jpeg", "image/webp", "image/gif"])

export function isSafeInlineImageMime(mime: string): boolean {
  return SAFE_IMAGE_MIMES.has(mime.toLowerCase())
}

function timestampedName(mime: string): string {
  const d = new Date()
  const pad = (n: number) => String(n).padStart(2, "0")
  const stamp = `${d.getFullYear()}${pad(d.getMonth() + 1)}${pad(d.getDate())}-${pad(d.getHours())}${pad(d.getMinutes())}${pad(d.getSeconds())}`
  const ext = mime === "image/jpeg" ? "jpg" : mime.split("/")[1] || "png"
  return `pasted-image-${stamp}.${ext}`
}

let localIdSeq = 0
const nextLocalId = () => `draft-${++localIdSeq}-${Date.now().toString(36)}`

/**
 * Draft attachments for the composer: client-side validation against the live
 * UploadsConfig, immediate upload, object-URL previews, and ContentPart assembly.
 */
export function useDraftAttachments({
  sessionId,
  limits,
  supportsVision,
  hasVisionFallback,
}: {
  sessionId?: string
  limits?: UploadsConfig | null
  supportsVision?: boolean | null
  hasVisionFallback?: boolean
}) {
  const effectiveLimits = limits ?? DEFAULT_UPLOADS_CONFIG
  const [items, setItems] = useState<DraftAttachment[]>([])
  const [error, setError] = useState<string | null>(null)
  // Latest values for callbacks that must not change identity on each render.
  const limitsRef = useRef(effectiveLimits)
  limitsRef.current = effectiveLimits
  const readyItemsRef = useRef<DraftAttachment[]>([])
  readyItemsRef.current = items.filter((it) => it.status === "ready" && it.record)
  const itemsRef = useRef(items)
  itemsRef.current = items
  // Object URLs live here so unmount cleanup can revoke them all.
  const previewUrlsRef = useRef(new Map<string, string>())

  useEffect(() => {
    const urls = previewUrlsRef.current
    return () => {
      for (const url of urls.values()) URL.revokeObjectURL(url)
      urls.clear()
    }
  }, [])

  // Clear stale vision/validation errors when switching models or profiles.
  useEffect(() => {
    setError(null)
  }, [supportsVision, hasVisionFallback])

  const remove = useCallback((localId: string) => {
    const target = itemsRef.current.find((it) => it.localId === localId)
    if (!target) return
    if (target.previewUrl) {
      URL.revokeObjectURL(target.previewUrl)
      previewUrlsRef.current.delete(localId)
    }
    if (target.record) {
      // Server-side draft cleanup; harmless if it was already attached.
      void api.deleteAttachment(target.record.id).catch(() => {})
    }
    itemsRef.current = itemsRef.current.filter((it) => it.localId !== localId)
    setItems((prev) => prev.filter((it) => it.localId !== localId))
  }, [])

  const clear = useCallback(() => {
    for (const it of itemsRef.current) {
      if (it.previewUrl) {
        URL.revokeObjectURL(it.previewUrl)
        previewUrlsRef.current.delete(it.localId)
      }
    }
    itemsRef.current = []
    setItems([])
    setError(null)
  }, [])

  const addFiles = useCallback(
    (files: File[] | FileList) => {
      const incoming = Array.from(files)
      if (incoming.length === 0) return
      setError(null)

      const errors: string[] = []
      const accepted: DraftAttachment[] = []
      let count = itemsRef.current.length
      let totalBytes = itemsRef.current.reduce((sum, it) => sum + it.sizeBytes, 0)

      for (const file of incoming) {
        const isImage = isImageFile(file)
        let filename = file.name
        if (isImage && (!filename || filename === "image.png")) {
          filename = timestampedName(file.type)
        }

        if (count >= limitsRef.current.max_files_per_message) {
          errors.push(
            `Limit reached: at most ${limitsRef.current.max_files_per_message} attachments per message.`,
          )
          break
        }
        if (file.size > limitsRef.current.max_file_bytes) {
          errors.push(
            `"${filename}" is too large (${formatBytes(file.size)}, max ${formatBytes(limitsRef.current.max_file_bytes)}).`,
          )
          continue
        }
        if (totalBytes + file.size > limitsRef.current.max_message_total_bytes) {
          errors.push(
            `Total attachment size would exceed ${formatBytes(limitsRef.current.max_message_total_bytes)} per message.`,
          )
          continue
        }
        if (isImage && supportsVision === false && !hasVisionFallback) {
          errors.push(
            "The selected model does not support image inputs. Switch to a vision-capable model or attach non-image files.",
          )
          continue
        }

        const localId = nextLocalId()
        const previewUrl = isImage ? URL.createObjectURL(file) : undefined
        if (previewUrl) previewUrlsRef.current.set(localId, previewUrl)
        accepted.push({
          localId,
          file,
          filename,
          mimeType: file.type || "application/octet-stream",
          sizeBytes: file.size,
          isImage,
          previewUrl,
          status: "uploading",
        })
        count += 1
        totalBytes += file.size
      }

      if (accepted.length === 0) {
        if (errors.length > 0) setError(errors.join(" "))
        return
      }

      // Optimistic ref update so rapid consecutive addFiles calls validate correctly.
      itemsRef.current = [...itemsRef.current, ...accepted]
      setItems(itemsRef.current)

      for (const { localId, file, filename } of accepted) {
        void api
          .uploadAttachment(file, sessionId, filename)
          .then((record) => {
            const stillPresent = itemsRef.current.some((it) => it.localId === localId)
            if (!stillPresent) {
              // User removed the draft while the upload was in flight: clean up server-side.
              void api.deleteAttachment(record.id).catch(() => {})
              return
            }
            setItems((current) =>
              current.map((it) =>
                it.localId === localId ? { ...it, status: "ready", record } : it,
              ),
            )
          })
          .catch((err: unknown) => {
            setItems((current) =>
              current.map((it) =>
                it.localId === localId
                  ? {
                      ...it,
                      status: "error",
                      error: err instanceof Error ? err.message : `Upload failed (${String(err)})`,
                    }
                  : it,
              ),
            )
          })
      }

      if (errors.length > 0) setError(errors.join(" "))
    },
    [sessionId, supportsVision, hasVisionFallback],
  )

  const clearError = useCallback(() => setError(null), [])

  const buildParts = useCallback((text: string): ContentPart[] => {
    const parts: ContentPart[] = []
    const trimmed = text.trim()
    if (trimmed) parts.push({ type: "text", text: trimmed })
    for (const item of readyItemsRef.current) {
      if (!item.record) continue
      parts.push({
        type: "attachment",
        id: item.record.id,
        filename: item.record.filename,
        mime_type: item.record.mime_type,
        size_bytes: item.record.size_bytes,
      })
    }
    return parts
  }, [])

  const isUploading = items.some((it) => it.status === "uploading")
  const readyCount = readyItemsRef.current.length
  const hasAny = items.length > 0

  return useMemo(
    () => ({
      items,
      addFiles,
      remove,
      clear,
      clearError,
      error,
      isUploading,
      readyCount,
      hasAny,
      buildParts,
    }),
    [
      items,
      addFiles,
      remove,
      clear,
      clearError,
      error,
      isUploading,
      readyCount,
      hasAny,
      buildParts,
    ],
  )
}
