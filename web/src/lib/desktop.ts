/**
 * Bridge exposed by the Electron desktop shell (see desktop/preload.cjs).
 * Absent in the browser and on mobile.
 */
export interface ZhermexDesktopBridge {
  /** Desktop app version (package.json), for the server version check. */
  getVersion: () => Promise<string>
  /** Persist the auth token in the OS keychain (safeStorage). */
  saveToken: (token: string) => Promise<void>
  /** Drop the local token and reopen the desktop onboarding. */
  logout: () => Promise<void>
}

declare global {
  interface Window {
    zhermexDesktop?: ZhermexDesktopBridge
  }
}

export function isDesktopApp(): boolean {
  return typeof window !== "undefined" && window.zhermexDesktop !== undefined
}
