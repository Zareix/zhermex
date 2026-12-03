/**
 * Desktop vs server version compatibility (issue #25).
 * Deliberately light: no capability negotiation, just a version comparison.
 */

function majorMinor(version: string): [number, number] | null {
  const match = /^v?(\d+)\.(\d+)\./.exec(version.trim())
  if (!match) return null
  return [Number(match[1]), Number(match[2])]
}

export type VersionMismatch = {
  level: "block" | "warn"
  /** Which side is the older one, i.e. which one to update. */
  outdated: "desktop" | "server"
  desktop: string
  server: string
}

/** Different major → block, different minor → warn, patch difference → fine. */
export function versionMismatch(desktop: string, server: string): VersionMismatch | null {
  const d = majorMinor(desktop)
  const s = majorMinor(server)
  if (!d || !s) return null
  if (d[0] !== s[0]) {
    return { level: "block", outdated: d[0] < s[0] ? "desktop" : "server", desktop, server }
  }
  if (d[1] !== s[1]) {
    return { level: "warn", outdated: d[1] < s[1] ? "desktop" : "server", desktop, server }
  }
  return null
}
