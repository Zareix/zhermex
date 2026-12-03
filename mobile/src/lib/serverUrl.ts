export function normalizeServerUrl(raw: string): string {
  const trimmed = raw.trim().replace(/\/+$/, '')
  if (trimmed.length === 0) {
    return 'http://localhost:8787'
  }
  if (/^https?:\/\//i.test(trimmed)) {
    return trimmed
  }
  return `http://${trimmed}`
}

const LOOPBACK_SERVER_URL = /^http:\/\/(?:localhost|127\.0\.0\.1|\[::1\])(?::\d+)?(?:[/?#]|$)/i

/** True when the server is plain HTTP outside loopback, so bearer tokens travel unencrypted. */
export function isInsecureServerUrl(raw: string): boolean {
  const url = normalizeServerUrl(raw)
  return /^http:\/\//i.test(url) && !LOOPBACK_SERVER_URL.test(url)
}
