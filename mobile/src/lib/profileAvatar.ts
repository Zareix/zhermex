import type { ProfileAvatar, ProfileRecord } from '../api/types'

/** The 18 bot-avatars body types, same order as the web/server list. */
export const BOT_AVATAR_TYPES = [
  'clover', 'flower', 'triangle', 'square', 'blob', 'ghost', 'circle', 'drop',
  'star', 'droid', 'mech', 'alien', 'hexagon', 'cat', 'cloud', 'pill',
  'pebble', 'puddle',
] as const

/** Per-body-type preset colours (mirrors `bot-avatars` botAvatarPalette). */
export const BOT_AVATAR_COLORS: Record<(typeof BOT_AVATAR_TYPES)[number], string> = {
  clover: '#41C4FF', flower: '#2FCB7A', triangle: '#DC48FF', square: '#35B8FF',
  blob: '#2FCB7A', ghost: '#F4F2FA', circle: '#9A62FF', drop: '#1ED3C6',
  star: '#EFDB8E', droid: '#D5DBEA', mech: '#95A6C4', alien: '#9CD66A',
  hexagon: '#EB7575', cat: '#EAA06F', cloud: '#CFD5E4', pill: '#ACAAF3',
  pebble: '#ABC793', puddle: '#EE8BDB',
}

/**
 * Deterministic avatar for profiles without a custom one: hash the slug into
 * the 18 body types (same derivation as the web app).
 */
export function defaultProfileAvatar(slug: string): ProfileAvatar {
  let hash = 0
  for (let i = 0; i < slug.length; i++) {
    hash = (hash * 31 + slug.charCodeAt(i)) >>> 0
  }
  const bot = BOT_AVATAR_TYPES[hash % BOT_AVATAR_TYPES.length]
  return { bot, color: BOT_AVATAR_COLORS[bot], shading: 'fabric', face: 'eyes' }
}

/**
 * Normalized avatar for native rendering: the server serializes missing fields
 * as null and the native view bridge rejects null strings.
 */
export function profileAvatarOf(profile?: Pick<ProfileRecord, 'slug' | 'avatar'> | null): ProfileAvatar {
  const avatar = profile?.avatar ?? defaultProfileAvatar(profile?.slug ?? '')
  const bot = (avatar.bot in BOT_AVATAR_COLORS ? avatar.bot : 'clover') as keyof typeof BOT_AVATAR_COLORS
  return {
    bot,
    color: avatar.color ?? BOT_AVATAR_COLORS[bot],
    shading: avatar.shading ?? 'fabric',
    face: avatar.face ?? 'eyes',
  }
}

/** Tool name -> thinking-orb state while the tool runs (mirrors the web app). */
export function orbStateForTool(name: string): string {
  switch (name) {
    case 'terminal':
    case 'execute_code':
      return 'solving'
    case 'web_fetch':
    case 'web_search':
    case 'mcp_reload':
      return 'searching'
    case 'write_file':
    case 'patch':
    case 'notify':
      return 'shaping'
    case 'read_file':
    case 'search_files':
    case 'memory_read':
    case 'memory_write':
    case 'skill_view':
    case 'skill_manage':
    case 'config_read':
    case 'config_patch':
    case 'session_search':
    case 'session_read':
      return 'searching'
    case 'cron_manage':
      return 'breathing'
    default:
      return name.startsWith('mcp__') ? 'working' : 'searching'
  }
}
