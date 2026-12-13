import Foundation

/// The 18 bot-avatars body types, same order as the web/server list.
public let botAvatarTypes: [String] = [
  "clover", "flower", "triangle", "square", "blob", "ghost", "circle", "drop",
  "star", "droid", "mech", "alien", "hexagon", "cat", "cloud", "pill",
  "pebble", "puddle",
]

/// Per-body-type preset colours (mirrors `bot-avatars` botAvatarPalette).
public let botAvatarColors: [String: String] = [
  "clover": "#41C4FF",
  "flower": "#2FCB7A",
  "triangle": "#DC48FF",
  "square": "#35B8FF",
  "blob": "#2FCB7A",
  "ghost": "#F4F2FA",
  "circle": "#9A62FF",
  "drop": "#1ED3C6",
  "star": "#EFDB8E",
  "droid": "#D5DBEA",
  "mech": "#95A6C4",
  "alien": "#9CD66A",
  "hexagon": "#EB7575",
  "cat": "#EAA06F",
  "cloud": "#CFD5E4",
  "pill": "#ACAAF3",
  "pebble": "#ABC793",
  "puddle": "#EE8BDB",
]

/// Deterministic avatar for profiles without a custom one: hash the slug into
/// the 18 body types (same derivation as the web app).
public func defaultProfileAvatar(_ slug: String) -> ProfileAvatar {
  var hash: UInt32 = 0
  for unit in slug.utf16 {
    hash = hash &* 31 &+ UInt32(unit)
  }
  let bot = botAvatarTypes[Int(hash) % botAvatarTypes.count]
  return ProfileAvatar(
    bot: bot,
    color: botAvatarColors[bot],
    shading: "fabric",
    face: "eyes"
  )
}

/// Normalized avatar with defaults populated for any missing fields.
public func profileAvatarOf(slug: String?, avatar: ProfileAvatar?) -> ProfileAvatar {
  let raw = avatar ?? defaultProfileAvatar(slug ?? "")
  let bot = botAvatarColors[raw.bot] != nil ? raw.bot : "clover"
  return ProfileAvatar(
    bot: bot,
    color: raw.color ?? botAvatarColors[bot],
    shading: raw.shading ?? "fabric",
    hat: raw.hat,
    glasses: raw.glasses,
    headphones: raw.headphones,
    bowTie: raw.bowTie,
    face: raw.face ?? "eyes"
  )
}

public func profileAvatarOf(_ profile: ProfileRecord?) -> ProfileAvatar {
  profileAvatarOf(slug: profile?.slug, avatar: profile?.avatar)
}

/// Tool name -> thinking-orb state while the tool runs (mirrors the web app).
public func orbStateForTool(_ name: String) -> String {
  switch name {
  case "terminal", "execute_code":
    return "solving"
  case "web_fetch", "web_search", "mcp_reload":
    return "searching"
  case "write_file", "patch", "notify":
    return "shaping"
  case "read_file", "search_files", "memory_read", "memory_write",
    "skill_view", "skill_manage", "config_read", "config_patch",
    "session_search", "session_read":
    return "searching"
  case "cron_manage":
    return "breathing"
  default:
    return name.hasPrefix("mcp__") ? "working" : "searching"
  }
}
