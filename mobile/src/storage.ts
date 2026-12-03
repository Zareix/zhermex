import { Keychain } from 'app-keychain'
import { MMKV } from 'nitro-mmkv'

const settingsStore = new MMKV({ id: 'zhermex.settings' })
const seqStore = new MMKV({ id: 'zhermex.session-seq' })

const KEYCHAIN_SERVICE = 'com.zhermex.mobile'
const KEYCHAIN_TOKEN_ACCOUNT = 'auth.bearer_token'
const KEYCHAIN_SERVER_URL_ACCOUNT = 'settings.server_url'
const KEYCHAIN_PROFILE_SLUG_ACCOUNT = 'settings.profile_slug'

const DEFAULT_SERVER_URL = 'http://localhost:8787'

function mirrorKeychainValue(account: string, value: string | null): void {
  try {
    if (value && value.length > 0) {
      Keychain.setString(KEYCHAIN_SERVICE, account, value)
    } else {
      Keychain.remove(KEYCHAIN_SERVICE, account)
    }
  } catch (error) {
    console.error(`Keychain sync failed for ${account}:`, error)
  }
}

export const settingsStorage = {
  getServerUrl(): string {
    return settingsStore.getString('serverUrl') ?? DEFAULT_SERVER_URL
  },
  setServerUrl(url: string): void {
    const trimmed = url.trim().replace(/\/+$/, '')
    const resolved = trimmed.length > 0 ? trimmed : DEFAULT_SERVER_URL
    settingsStore.set('serverUrl', resolved)
    mirrorKeychainValue(KEYCHAIN_SERVER_URL_ACCOUNT, resolved)
  },
  getProfileSlug(): string | null {
    const slug = settingsStore.getString('profileSlug')?.trim()
    return slug && slug.length > 0 ? slug : null
  },
  setProfileSlug(slug: string | null): void {
    const trimmed = slug?.trim() ?? ''
    if (trimmed.length > 0) {
      settingsStore.set('profileSlug', trimmed)
      mirrorKeychainValue(KEYCHAIN_PROFILE_SLUG_ACCOUNT, trimmed)
    } else {
      settingsStore.remove('profileSlug')
      mirrorKeychainValue(KEYCHAIN_PROFILE_SLUG_ACCOUNT, null)
    }
  },
  syncNativeSettings(): void {
    mirrorKeychainValue(KEYCHAIN_SERVER_URL_ACCOUNT, this.getServerUrl())
    mirrorKeychainValue(KEYCHAIN_PROFILE_SLUG_ACCOUNT, this.getProfileSlug())
  },
  getSessionLastSeq(sessionId: string): number {
    return seqStore.getNumber(sessionId) ?? 0
  },
  setSessionLastSeq(sessionId: string, seq: number): void {
    const current = seqStore.getNumber(sessionId) ?? 0
    if (seq > current) {
      seqStore.set(sessionId, seq)
    }
  },
  clearSessionSeq(sessionId: string): void {
    seqStore.remove(sessionId)
  },
  clearAllSessionSeqs(): void {
    seqStore.clearAll()
  },
}

export const tokenStorage = {
  getToken(): string | null {
    try {
      const value = Keychain.getString(KEYCHAIN_SERVICE, KEYCHAIN_TOKEN_ACCOUNT)
      return value && value.length > 0 ? value : null
    } catch (error) {
      console.error('Keychain read failed:', error)
      return null
    }
  },
  setToken(token: string): void {
    Keychain.setString(KEYCHAIN_SERVICE, KEYCHAIN_TOKEN_ACCOUNT, token)
  },
  clearToken(): void {
    try {
      Keychain.remove(KEYCHAIN_SERVICE, KEYCHAIN_TOKEN_ACCOUNT)
    } catch (error) {
      console.error('Keychain remove failed:', error)
    }
  },
}
