export type DeepLinkAction =
  | {
      type: 'new_chat'
      prompt?: string
      autoSend: boolean
      modelOverride?: string
      profileSlug?: string
    }
  | {
      type: 'open_session'
      sessionId: string
      title?: string
      profileSlug?: string
    }

function safeDecode(value: string): string {
  try {
    return decodeURIComponent(value.replace(/\+/g, ' '))
  } catch {
    return value
  }
}

function parseQuery(queryString: string): Record<string, string> {
  const params: Record<string, string> = {}
  if (!queryString) return params
  for (const part of queryString.split('&')) {
    if (!part) continue
    const eqIndex = part.indexOf('=')
    const rawKey = eqIndex >= 0 ? part.slice(0, eqIndex) : part
    const rawValue = eqIndex >= 0 ? part.slice(eqIndex + 1) : ''
    const key = safeDecode(rawKey).trim()
    if (!key) continue
    params[key] = safeDecode(rawValue)
  }
  return params
}

function isTruthyFlag(value: string | undefined): boolean {
  if (!value) return false
  const normalized = value.trim().toLowerCase()
  return normalized === '1' || normalized === 'true' || normalized === 'yes'
}

function nonEmpty(value: string | undefined): string | undefined {
  const trimmed = value?.trim()
  return trimmed && trimmed.length > 0 ? trimmed : undefined
}

/**
 * Parses `zhermex://` deep links used by iOS App Intents and Bark notifications:
 * - `zhermex://new?prompt=...&auto_send=1&model=...&profile=...`
 * - `zhermex://chat` (alias for `new`)
 * - `zhermex://session/<id>?title=...&profile=...`
 * - `zhermex://chat/<id>?title=...&profile=...`
 */
export function parseZhermexDeepLink(rawUrl: string): DeepLinkAction | null {
  const trimmed = rawUrl.trim()
  if (!/^zhermex:\/\//i.test(trimmed)) {
    return null
  }

  const withoutScheme = trimmed.replace(/^zhermex:\/\//i, '')
  const hashIndex = withoutScheme.indexOf('#')
  const withoutHash = hashIndex >= 0 ? withoutScheme.slice(0, hashIndex) : withoutScheme
  const queryIndex = withoutHash.indexOf('?')
  const pathPart = queryIndex >= 0 ? withoutHash.slice(0, queryIndex) : withoutHash
  const queryPart = queryIndex >= 0 ? withoutHash.slice(queryIndex + 1) : ''

  const segments = pathPart
    .split('/')
    .map((segment) => safeDecode(segment).trim())
    .filter((segment) => segment.length > 0)

  const params = parseQuery(queryPart)
  const profileSlug = nonEmpty(params.profile)
  const route = segments[0]?.toLowerCase() ?? 'new'

  if (route === 'session' || (route === 'chat' && segments.length >= 2)) {
    const sessionId = nonEmpty(segments[1] ?? params.id ?? params.session_id)
    if (!sessionId) {
      return null
    }
    return {
      type: 'open_session',
      sessionId,
      title: nonEmpty(params.title),
      profileSlug,
    }
  }

  if (route === 'new' || route === 'chat') {
    const sessionIdParam = nonEmpty(params.session_id)
    if (sessionIdParam) {
      return {
        type: 'open_session',
        sessionId: sessionIdParam,
        title: nonEmpty(params.title),
        profileSlug,
      }
    }
    return {
      type: 'new_chat',
      prompt: nonEmpty(params.prompt ?? params.message ?? params.text),
      autoSend: isTruthyFlag(params.auto_send ?? params.send),
      modelOverride: nonEmpty(params.model),
      profileSlug,
    }
  }

  return null
}
