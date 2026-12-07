import { Android, iOS, type HybridObject } from 'nitro-core'

export * from '#nitro/AttachmentPicker'

export interface PickedAttachment {
  /** Bare absolute filesystem path in app temp directory (no file:// prefix). */
  path: string
  filename: string
  mimeType: string
  sizeBytes: number
  isImage: boolean
}

@iOS({ language: 'swift', implementation: { className: 'HybridAttachmentPicker' } })
@Android({ language: 'kotlin', implementation: { className: 'HybridAttachmentPicker' } })
export declare class AttachmentPicker extends HybridObject {
  public constructor()
  pickImages(maxSelection: number): Promise<PickedAttachment[]>
  pickFiles(maxSelection: number): Promise<PickedAttachment[]>
  hasClipboardAttachment(): boolean
  readClipboardAttachments(): Promise<PickedAttachment[]>
  setOnPasteAttachments(callback?: (items: PickedAttachment[]) => void): void
  removeTempFile(path: string): void
}
