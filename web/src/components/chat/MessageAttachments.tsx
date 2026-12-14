import {
  DownloadSimpleIcon,
  FileArchiveIcon,
  FileCodeIcon,
  FileCsvIcon,
  FileIcon,
  FileImageIcon,
  FilePdfIcon,
  FileTextIcon,
} from "@phosphor-icons/react"
import { useState } from "react"

import { HtmlAttachmentBlock } from "@/components/chat/HtmlAttachmentBlock"
import { formatBytes, isSafeInlineImageMime } from "@/components/chat/useDraftAttachments"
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
  ResponsiveDialog,
  ResponsiveDialogContent,
  ResponsiveDialogDescription,
  ResponsiveDialogFooter,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
} from "@/components/ui/responsive-dialog"
import { type ContentPart, getAttachmentUrl } from "@/lib/api"
import { isHtmlAttachment } from "@/lib/html-preview"

interface AttachmentPreview {
  url: string
  filename: string
  sizeBytes?: number
}

function fileTypeIcon(mime: string) {
  const m = mime.toLowerCase()
  if (m.includes("pdf")) return FilePdfIcon
  if (m.includes("csv")) return FileCsvIcon
  if (
    m.includes("javascript") ||
    m.includes("python") ||
    m.includes("rust") ||
    m.includes("typescript") ||
    m.includes("shell") ||
    m.endsWith("/sql")
  )
    return FileCodeIcon
  if (m.startsWith("text/") || m.includes("json") || m.includes("yaml") || m.includes("xml"))
    return FileTextIcon
  if (m.includes("zip") || m.includes("tar") || m.includes("gzip") || m.includes("compressed"))
    return FileArchiveIcon
  if (m.startsWith("image/")) return FileImageIcon
  return FileIcon
}

/**
 * Renders attachment / image_url parts of a message: inline image thumbnails
 * (with a ResponsiveDialog lightbox) and file chips with download links.
 */
export function MessageAttachments({
  parts,
  compact = false,
  variant = "user",
}: {
  parts: Extract<ContentPart, { type: "attachment" | "image_url" }>[]
  compact?: boolean
  variant?: "user" | "assistant"
}) {
  const [preview, setPreview] = useState<AttachmentPreview | null>(null)

  if (parts.length === 0) return null

  const images: AttachmentPreview[] = []
  const htmlFiles: Extract<ContentPart, { type: "attachment" }>[] = []
  const files: Extract<ContentPart, { type: "attachment" }>[] = []

  for (const part of parts) {
    if (part.type === "image_url") {
      images.push({ url: part.url, filename: "image" })
    } else if (isSafeInlineImageMime(part.mime_type)) {
      images.push({
        url: getAttachmentUrl(part.id),
        filename: part.filename,
        sizeBytes: part.size_bytes,
      })
    } else if (
      variant === "assistant" &&
      !compact &&
      isHtmlAttachment(part.mime_type, part.filename)
    ) {
      htmlFiles.push(part)
    } else {
      files.push(part)
    }
  }

  return (
    <>
      {images.length > 0 && (
        <div
          className={
            variant === "assistant"
              ? "flex flex-wrap gap-2.5"
              : compact
                ? "flex flex-wrap gap-1.5"
                : "flex flex-wrap gap-2"
          }
        >
          {images.map((img, idx) => (
            <button
              key={`${img.url}-${idx}`}
              type="button"
              className={
                variant === "assistant"
                  ? "group/thumb relative overflow-hidden rounded-xl border bg-muted/40 transition-opacity hover:opacity-95"
                  : "group/thumb relative overflow-hidden rounded-lg border bg-muted transition-opacity hover:opacity-90"
              }
              onClick={() => setPreview(img)}
              aria-label={`Preview ${img.filename}`}
            >
              <img
                src={img.url}
                alt={img.filename}
                // User thumbnails have fixed dimensions; assistant images are auto-sized,
                // so eager loading prevents height jumps when scrolling up through history.
                loading={variant === "assistant" ? "eager" : "lazy"}
                className={
                  variant === "assistant"
                    ? "max-h-80 max-w-full object-contain sm:max-w-md"
                    : compact
                      ? "size-12 object-cover"
                      : "size-24 object-cover transition-transform group-hover/thumb:scale-[1.03]"
                }
              />
            </button>
          ))}
        </div>
      )}

      {htmlFiles.length > 0 && (
        <div className="flex w-full min-w-0 flex-col gap-2.5">
          {htmlFiles.map((file) => (
            <HtmlAttachmentBlock key={file.id} attachment={file} />
          ))}
        </div>
      )}

      {files.length > 0 && (
        <AttachmentGroup className={compact ? "gap-1.5 py-0.5" : undefined}>
          {files.map((file) => {
            const Icon = fileTypeIcon(file.mime_type)
            const url = getAttachmentUrl(file.id)
            return (
              <Attachment key={file.id} size={compact ? "xs" : "sm"} state="done">
                <AttachmentMedia variant="icon">
                  <Icon weight="duotone" />
                </AttachmentMedia>
                <AttachmentContent>
                  <AttachmentTitle>{file.filename}</AttachmentTitle>
                  <AttachmentDescription>{formatBytes(file.size_bytes)}</AttachmentDescription>
                </AttachmentContent>
                <AttachmentActions>
                  <AttachmentAction
                    variant="ghost"
                    render={<a href={url} download={file.filename} />}
                    aria-label={`Download ${file.filename}`}
                    title={`Download ${file.filename}`}
                  >
                    <DownloadSimpleIcon />
                  </AttachmentAction>
                </AttachmentActions>
              </Attachment>
            )
          })}
        </AttachmentGroup>
      )}

      <ResponsiveDialog open={preview !== null} onOpenChange={(open) => !open && setPreview(null)}>
        {preview && (
          <ResponsiveDialogContent className="w-fit max-w-[92vw] min-w-80">
            <ResponsiveDialogHeader>
              <ResponsiveDialogTitle className="truncate pr-6">
                {preview.filename}
              </ResponsiveDialogTitle>
              {preview.sizeBytes !== undefined && (
                <ResponsiveDialogDescription>
                  {formatBytes(preview.sizeBytes)}
                </ResponsiveDialogDescription>
              )}
            </ResponsiveDialogHeader>
            <img
              src={preview.url}
              alt={preview.filename}
              className="max-h-[75dvh] w-auto object-contain"
            />
            <ResponsiveDialogFooter>
              <a
                href={preview.url}
                download={preview.filename}
                className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-primary px-2.5 text-sm font-medium text-primary-foreground hover:bg-primary/80"
              >
                <DownloadSimpleIcon className="size-4" />
                <span>Download</span>
              </a>
            </ResponsiveDialogFooter>
          </ResponsiveDialogContent>
        )}
      </ResponsiveDialog>
    </>
  )
}
