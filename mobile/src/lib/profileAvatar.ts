import type { ProfileAvatar, ProfileRecord } from '../api/types'

/** The 18 bot-avatars body types, same order as the web/server list. */
export const BOT_AVATAR_TYPES = [
  'clover', 'flower', 'triangle', 'square', 'blob', 'ghost', 'circle', 'drop',
  'star', 'droid', 'mech', 'alien', 'hexagon', 'cat', 'cloud', 'pill',
  'pebble', 'puddle',
] as const

/**
 * Deterministic avatar for profiles without a custom one: hash the slug into
 * the 18 body types (same derivation as the web app).
 */
export function defaultProfileAvatar(slug: string): ProfileAvatar {
  let hash = 0
  for (let i = 0; i < slug.length; i++) {
    hash = (hash * 31 + slug.charCodeAt(i)) >>> 0
  }
  return { bot: BOT_AVATAR_TYPES[hash % BOT_AVATAR_TYPES.length] }
}

export function profileAvatarOf(profile?: Pick<ProfileRecord, 'slug' | 'avatar'> | null): ProfileAvatar {
  return profile?.avatar ?? defaultProfileAvatar(profile?.slug ?? '')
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
