import { Android, iOS, type HybridObject } from 'nitro-core'
import type { DeepLinkSubscription } from './DeepLinkSubscription'

export * from '#nitro/DeepLink'

/** Native incoming URL / AppIntent deep-link bridge (`zhermex://`). */
@iOS({ language: 'swift', implementation: { className: 'HybridDeepLink' } })
@Android({ language: 'kotlin', implementation: { className: 'HybridDeepLink' } })
export declare class DeepLink extends HybridObject {
  static consumePendingUrl(): string | undefined
  static addOnUrlListener(listener: (url: string) => void): DeepLinkSubscription
}
