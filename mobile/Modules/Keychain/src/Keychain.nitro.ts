import { Android, iOS, type HybridObject } from 'nitro-core'

export * from '#nitro/Keychain'

@iOS({ language: 'swift', implementation: { className: 'HybridKeychain' } })
@Android({ language: 'kotlin', implementation: { className: 'HybridKeychain' } })
export declare class Keychain extends HybridObject {
  static getString(service: string, account: string): string | undefined
  static setString(service: string, account: string, value: string): void
  static remove(service: string, account: string): boolean
}
