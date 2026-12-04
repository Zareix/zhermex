import { Image, View } from 'nitro-ui-renderer'
import { useTheme } from '../theme'

import brainIcon from '../assets/icons/brain.svg'
import toolBellIcon from '../assets/icons/tool-bell.svg'
import toolBookOpenIcon from '../assets/icons/tool-book-open.svg'
import toolClockIcon from '../assets/icons/tool-clock.svg'
import toolCodeIcon from '../assets/icons/tool-code.svg'
import toolEyeIcon from '../assets/icons/tool-eye.svg'
import toolFileTextIcon from '../assets/icons/tool-file-text.svg'
import toolGearSixIcon from '../assets/icons/tool-gear-six.svg'
import toolGlobeIcon from '../assets/icons/tool-globe.svg'
import toolMagnifyingGlassIcon from '../assets/icons/tool-magnifying-glass.svg'
import toolPlugsConnectedIcon from '../assets/icons/tool-plugs-connected.svg'
import toolTerminalIcon from '../assets/icons/tool-terminal.svg'
import toolWrenchIcon from '../assets/icons/tool-wrench.svg'

function toolAssetFor(name: string) {
  switch (name) {
    case 'terminal':
      return toolTerminalIcon
    case 'execute_code':
      return toolCodeIcon
    case 'read_file':
    case 'write_file':
    case 'patch':
      return toolFileTextIcon
    case 'search_files':
    case 'session_search':
    case 'session_read':
      return toolMagnifyingGlassIcon
    case 'memory_read':
    case 'memory_write':
      return brainIcon
    case 'skill_view':
    case 'skill_manage':
      return toolBookOpenIcon
    case 'config_read':
    case 'config_patch':
      return toolGearSixIcon
    case 'vision_analyze':
      return toolEyeIcon
    case 'web_fetch':
    case 'web_search':
      return toolGlobeIcon
    case 'notify':
      return toolBellIcon
    case 'cron_manage':
      return toolClockIcon
    case 'mcp_reload':
      return toolPlugsConnectedIcon
    default:
      return name.startsWith('mcp__') ? toolPlugsConnectedIcon : toolWrenchIcon
  }
}

/** Static tool icon shown once the call finishes (the running state uses an orb). */
export function ToolIcon({ name, isError = false }: { name: string; isError?: boolean }) {
  const { colors } = useTheme()
  return (
    <View layout={{ width: 16, height: 16 }}>
      <Image
        image={toolAssetFor(name)}
        resizeMode="contain"
        style={{ tintColor: isError ? colors.error : colors.textMuted }}
        layout={{ width: 16, height: 16 }}
      />
    </View>
  )
}
