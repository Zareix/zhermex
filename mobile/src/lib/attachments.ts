import { AttachmentPicker } from 'app-attachmentpicker'
import { ImageFactory, ImageLoader } from 'nitro-ui-renderer/hybrids'
import { zhermexApi } from '../api/client'

/**
 * Module-level singleton: one native hybrid object shared by ChatScreen, the
 * paste hook and the picker sheet, so instances are not recreated per render.
 */
export const attachmentPicker = new AttachmentPicker()

/**
 * Sheet → ChatScreen action bridge (same tiny emitter pattern as chatBridge).
 * The sheet pops itself first, then ChatScreen opens the native picker so
 * UIKit never presents a picker on top of a dismissing modal sheet.
 */
export type AttachmentAction = 'pick_images' | 'pick_files' | 'paste_clipboard'

type AttachmentActionListener = (action: AttachmentAction) => void

const actionListeners = new Set<AttachmentActionListener>()

export const attachmentBridge = {
  emitAction(action: AttachmentAction): void {
    for (const listener of actionListeners) {
      listener(action)
    }
  },
  subscribeActions(listener: AttachmentActionListener): () => void {
    actionListeners.add(listener)
    return () => {
      actionListeners.delete(listener)
    }
  },
}

const IMAGE_MIMES = new Set(['image/png', 'image/jpeg', 'image/webp', 'image/gif'])

/** Same allow-list as the server's `is_safe_inline_image` (attachments.rs). */
export function isSafeInlineImageMime(mime: string): boolean {
  return IMAGE_MIMES.has(mime.toLowerCase())
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  const kb = bytes / 1024
  if (kb < 1024) return `${kb < 10 ? Math.round(kb * 10) / 10 : Math.round(kb)} KB`
  const mb = kb / 1024
  return `${mb < 10 ? Math.round(mb * 10) / 10 : Math.round(mb)} MB`
}

// Memoized loaders so NitroUI List recycling never recreates/flickers them.
const localLoaders = new Map<string, ImageLoader>()
const remoteLoaders = new Map<string, ImageLoader>()
const MAX_CACHED_LOADERS = 64

function evictOldestIfNeeded(map: Map<string, ImageLoader>): void {
  if (map.size < MAX_CACHED_LOADERS) return
  const oldest = map.keys().next().value
  if (oldest !== undefined) {
    map.delete(oldest)
  }
}

/** Bare temp-dir path (no `file://` prefix), per ImageFactory's contract. */
export function getLocalImageLoader(path: string): ImageLoader {
  const existing = localLoaders.get(path)
  if (existing) return existing
  const loader = new ImageLoader(() => ImageFactory.loadFromFileAsync(path), {
    allowCaching: true,
    decodeOnLoad: true,
  })
  evictOldestIfNeeded(localLoaders)
  localLoaders.set(path, loader)
  return loader
}

/** Authenticated server attachment (`/api/v1/attachments/{id}`) loader. */
export function getRemoteAttachmentLoader(id: string): ImageLoader {
  const existing = remoteLoaders.get(id)
  if (existing) return existing
  const loader = new ImageLoader(() => zhermexApi.fetchAttachmentBytes(id), {
    allowCaching: true,
    decodeOnLoad: true,
  })
  evictOldestIfNeeded(remoteLoaders)
  remoteLoaders.set(id, loader)
  return loader
}

/** Attachment metadata shown in committed user message rows. */
export interface MessageAttachmentInfo {
  id?: string
  localPath?: string
  filename: string
  mimeType: string
  sizeBytes: number
  isImage: boolean
}

export function attachmentsFromParts(parts: import('../api/types').ContentPart[]): MessageAttachmentInfo[] {
  const out: MessageAttachmentInfo[] = []
  for (const part of parts) {
    if (part.type === 'attachment') {
      out.push({
        id: part.id,
        filename: part.filename,
        mimeType: part.mime_type,
        sizeBytes: part.size_bytes,
        isImage: isSafeInlineImageMime(part.mime_type),
      })
    } else if (part.type === 'image_url') {
      // Data/URL images carry no metadata; only usable as a fallback marker.
      out.push({
        filename: 'image',
        mimeType: 'image/*',
        sizeBytes: 0,
        isImage: true,
      })
    }
  }
  return out
}
