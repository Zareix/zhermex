import { createContext, useCallback, useContext, useEffect, useState, type ReactNode } from 'react'
import {
  ApiClientError,
  formatNetworkError,
  normalizeServerUrl,
  setUnauthorizedHandler,
  zhermexApi,
} from '../api/client'
import type { ProfileRecord, UserRecord } from '../api/types'
import { settingsStorage, tokenStorage } from '../storage'

export type AuthStatus = 'booting' | 'unauthenticated' | 'authenticated'

interface AuthContextValue {
  status: AuthStatus
  serverUrl: string
  user: UserRecord | null
  profiles: ProfileRecord[]
  activeProfile: ProfileRecord | null
  profileVersion: number
  bootError: string | null
  loginWithPassword: (serverUrl: string, username: string, password: string) => Promise<void>
  loginWithToken: (serverUrl: string, token: string) => Promise<void>
  switchProfile: (slug: string) => Promise<void>
  refreshProfiles: () => Promise<void>
  logout: () => Promise<void>
  retryBoot: () => Promise<void>
}

const AuthContext = createContext<AuthContextValue | null>(null)

export function AuthProvider({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<AuthStatus>('booting')
  const [serverUrl, setServerUrl] = useState(() => settingsStorage.getServerUrl())
  const [user, setUser] = useState<UserRecord | null>(null)
  const [profiles, setProfiles] = useState<ProfileRecord[]>([])
  const [activeProfile, setActiveProfile] = useState<ProfileRecord | null>(null)
  const [profileVersion, setProfileVersion] = useState(0)
  const [bootError, setBootError] = useState<string | null>(null)

  const hydrateSession = useCallback(async (url: string, token: string) => {
    const normalized = normalizeServerUrl(url)
    const [me, profileList] = await Promise.all([
      zhermexApi.me(normalized, token),
      zhermexApi.listProfiles(normalized, token),
    ])

    const savedSlug = settingsStorage.getProfileSlug()
    const matched =
      (savedSlug ? profileList.find((p) => p.slug === savedSlug) : undefined) ??
      me.active_profile ??
      profileList[0] ??
      null

    if (matched) {
      settingsStorage.setProfileSlug(matched.slug)
    }
    settingsStorage.setServerUrl(normalized)

    setServerUrl(normalized)
    setUser(me.user)
    setProfiles(profileList)
    setActiveProfile(matched)
    setBootError(null)
    setStatus('authenticated')
  }, [])

  const retryBoot = useCallback(async () => {
    settingsStorage.syncNativeSettings()
    const savedUrl = settingsStorage.getServerUrl()
    const savedToken = tokenStorage.getToken()
    setServerUrl(savedUrl)

    if (!savedToken) {
      setBootError(null)
      setStatus('unauthenticated')
      return
    }

    setStatus('booting')
    setBootError(null)
    try {
      await hydrateSession(savedUrl, savedToken)
    } catch (error) {
      if (error instanceof ApiClientError && (error.status === 401 || error.status === 403)) {
        tokenStorage.clearToken()
        settingsStorage.clearAllSessionSeqs()
        setUser(null)
        setProfiles([])
        setActiveProfile(null)
        setStatus('unauthenticated')
      } else {
        setBootError(formatNetworkError(error))
        setStatus('unauthenticated')
      }
    }
  }, [hydrateSession])

  useEffect(() => {
    void retryBoot()
  }, [retryBoot])

  // A revoked or expired token must not leave the app stuck on HTTP 401 screens.
  useEffect(() => {
    setUnauthorizedHandler(() => {
      tokenStorage.clearToken()
      settingsStorage.clearAllSessionSeqs()
      setUser(null)
      setProfiles([])
      setActiveProfile(null)
      setBootError('Your session expired. Please sign in again.')
      setStatus('unauthenticated')
    })
    return () => setUnauthorizedHandler(null)
  }, [])

  const loginWithPassword = useCallback(
    async (rawUrl: string, username: string, password: string) => {
      const normalized = normalizeServerUrl(rawUrl)
      const res = await zhermexApi.login(
        { username: username.trim(), password, label: 'Zhermex iOS' },
        normalized,
      )
      settingsStorage.setServerUrl(normalized)
      tokenStorage.setToken(res.token)
      settingsStorage.setProfileSlug(res.active_profile.slug)
      const profileList = await zhermexApi.listProfiles(normalized, res.token)
      setServerUrl(normalized)
      setUser(res.user)
      setProfiles(profileList)
      setActiveProfile(res.active_profile)
      setBootError(null)
      setProfileVersion((v) => v + 1)
      setStatus('authenticated')
    },
    [],
  )

  const loginWithToken = useCallback(
    async (rawUrl: string, rawToken: string) => {
      const normalized = normalizeServerUrl(rawUrl)
      const token = rawToken.trim()
      if (token.length === 0) {
        throw new Error('Please paste a personal API token.')
      }
      settingsStorage.setServerUrl(normalized)
      await hydrateSession(normalized, token)
      tokenStorage.setToken(token)
      setProfileVersion((v) => v + 1)
    },
    [hydrateSession],
  )

  const switchProfile = useCallback(
    async (slug: string) => {
      const next = profiles.find((p) => p.slug === slug)
      if (!next) return
      settingsStorage.setProfileSlug(next.slug)
      setActiveProfile(next)
      setProfileVersion((v) => v + 1)
    },
    [profiles],
  )

  const refreshProfiles = useCallback(async () => {
    const profileList = await zhermexApi.listProfiles()
    setProfiles(profileList)
    const currentSlug = settingsStorage.getProfileSlug()
    const matched =
      (currentSlug ? profileList.find((p) => p.slug === currentSlug) : undefined) ??
      profileList[0] ??
      null
    if (matched) {
      setActiveProfile(matched)
    }
  }, [])

  const logout = useCallback(async () => {
    try {
      await zhermexApi.logout()
    } catch {
      // Ignore network/already-revoked errors on logout
    }
    tokenStorage.clearToken()
    settingsStorage.clearAllSessionSeqs()
    setUser(null)
    setProfiles([])
    setActiveProfile(null)
    setBootError(null)
    setStatus('unauthenticated')
  }, [])

  return (
    <AuthContext.Provider
      value={{
        status,
        serverUrl,
        user,
        profiles,
        activeProfile,
        profileVersion,
        bootError,
        loginWithPassword,
        loginWithToken,
        switchProfile,
        refreshProfiles,
        logout,
        retryBoot,
      }}
    >
      {children}
    </AuthContext.Provider>
  )
}

export function useAuth(): AuthContextValue {
  const ctx = useContext(AuthContext)
  if (!ctx) {
    throw new Error('useAuth must be used inside AuthProvider')
  }
  return ctx
}
