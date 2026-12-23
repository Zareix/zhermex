import { useSyncExternalStore } from "react"

const NEW_CHAT_AVATAR_KEY = "zhermex:newchat-avatar-interactive"
const listeners = new Set<() => void>()

function subscribe(callback: () => void) {
  listeners.add(callback)
  return () => listeners.delete(callback)
}

function readNewChatAvatarInteractive(): boolean {
  try {
    return localStorage.getItem(NEW_CHAT_AVATAR_KEY) === "true"
  } catch {
    return false
  }
}

/** Client-side preference: make the large New chat avatar interactive. */
export function useNewChatAvatarInteractive(): [boolean, (next: boolean) => void] {
  const enabled = useSyncExternalStore(subscribe, readNewChatAvatarInteractive)
  const setEnabled = (next: boolean) => {
    try {
      localStorage.setItem(NEW_CHAT_AVATAR_KEY, String(next))
    } catch {
      // ignore storage errors
    }
    for (const listener of listeners) listener()
  }
  return [enabled, setEnabled]
}
