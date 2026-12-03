import { Android, iOS, type HybridObject } from 'nitro-core'

export * from '#nitro/Clipboard'

/** Native system clipboard access (UIPasteboard on iOS, ClipboardManager on Android). */
@iOS({ language: 'swift', implementation: { className: 'HybridClipboard' } })
@Android({ language: 'kotlin', implementation: { className: 'HybridClipboard' } })
export declare class Clipboard extends HybridObject {
  static setString(value: string): void
  static getString(): string | undefined
}
