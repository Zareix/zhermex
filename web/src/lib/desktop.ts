/** State of the desktop auto-update (electron-updater), pushed by the shell. */
export type DesktopUpdateStatus =
  | { state: "idle" }
  | { state: "available"; version: string }
  | { state: "downloading"; version: string; percent: number }
  | { state: "downloaded"; version: string }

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
  /** Auto-update state (last pushed by the shell). */
  getUpdateStatus: () => Promise<DesktopUpdateStatus>
  /** Quit and install a downloaded update. */
  installUpdate: () => Promise<void>
  /** Subscribe to update-state pushes; returns an unsubscribe function. */
  onUpdateStatus: (callback: (status: DesktopUpdateStatus) => void) => () => void
}

declare global {
  interface Window {
    zhermexDesktop?: ZhermexDesktopBridge
  }
}

export function isDesktopApp(): boolean {
  return typeof window !== "undefined" && window.zhermexDesktop !== undefined
}
