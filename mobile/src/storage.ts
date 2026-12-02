import { Keychain } from 'app-keychain'
import { MMKV } from 'nitro-mmkv'

const settingsStore = new MMKV({ id: 'zhermex.settings' })
const seqStore = new MMKV({ id: 'zhermex.session-seq' })

const KEYCHAIN_SERVICE = 'com.zhermex.mobile'
const KEYCHAIN_TOKEN_ACCOUNT = 'auth.bearer_token'

const DEFAULT_SERVER_URL = 'http://localhost:8787'

export const settingsStorage = {
  getServerUrl(): string {
    return settingsStore.getString('serverUrl') ?? DEFAULT_SERVER_URL
  },
  setServerUrl(url: string): void {
    const trimmed = url.trim().replace(/\/+$/, '')
    settingsStore.set('serverUrl', trimmed.length > 0 ? trimmed : DEFAULT_SERVER_URL)
  },
  getProfileSlug(): string | null {
    const slug = settingsStore.getString('profileSlug')?.trim()
    return slug && slug.length > 0 ? slug : null
  },
  setProfileSlug(slug: string | null): void {
    if (slug && slug.trim().length > 0) {
      settingsStore.set('profileSlug', slug.trim())
    } else {
      settingsStore.remove('profileSlug')
    }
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
