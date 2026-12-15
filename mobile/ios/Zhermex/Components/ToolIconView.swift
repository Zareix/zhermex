import SwiftUI

struct ToolIconView: View {
  let toolName: String
  var size: CGFloat = 14
  var color: Color? = nil

  @Environment(\.colorScheme) private var colorScheme

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    Image(systemName: Self.symbolName(for: toolName))
      .font(.system(size: size, weight: .medium))
      .foregroundStyle(color ?? palette.textMuted)
      .frame(width: size + 4, height: size + 4)
  }

  static func symbolName(for name: String) -> String {
    switch name {
    case "terminal":
      return "terminal"
    case "execute_code":
      return "chevron.left.forwardslash.chevron.right"
    case "read_file", "write_file", "patch":
      return "doc.text"
    case "search_files", "session_search", "web_search":
      return "magnifyingglass"
    case "memory_read", "memory_write", "skill_view", "skill_manage", "session_read":
      return "book"
    case "config_read", "config_patch":
      return "gearshape"
    case "vision_analyze":
      return "eye"
    case "web_fetch":
      return "globe"
    case "notify":
      return "bell"
    case "cron_manage":
      return "clock"
    case "mcp_reload":
      return "powerplug"
    case "request_secret":
      return "lock.shield"
    case "secret_manage":
      return "key"
    default:
      if name.hasPrefix("mcp__") {
        return "powerplug"
      }
      return "wrench"
    }
  }
}
