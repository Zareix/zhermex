import type { LiveToolCall, MessageRecord } from '../api/types'

export type ToolCallStatus = 'pending' | 'running' | 'done' | 'error'

export interface ToolResultEntry {
  content: string
  is_error: boolean
}

export interface ResolvedToolCall {
  id: string
  name: string
  arguments: unknown
  status: ToolCallStatus
  output: string
}

export function collectCommittedToolCallIds(messages: readonly MessageRecord[]): Set<string> {
  const ids = new Set<string>()
  for (const msg of messages) {
    for (const part of msg.parts) {
      if (part.type === 'tool_call') {
        ids.add(part.id)
      }
    }
  }
  return ids
}

export function filterUncommittedLiveToolCalls(
  liveToolCalls: readonly LiveToolCall[],
  committedToolCallIds: ReadonlySet<string>,
): LiveToolCall[] {
  return liveToolCalls.filter((tc) => !committedToolCallIds.has(tc.id))
}

export function resolveCommittedToolCall(
  call: { id: string; name: string; arguments: unknown },
  toolResults: ReadonlyMap<string, ToolResultEntry>,
  liveToolsById: ReadonlyMap<string, LiveToolCall>,
): ResolvedToolCall {
  const result = toolResults.get(call.id)
  if (result) {
    return {
      id: call.id,
      name: call.name,
      arguments: call.arguments,
      status: result.is_error ? 'error' : 'done',
      output: result.content,
    }
  }

  const live = liveToolsById.get(call.id)
  if (live) {
    return {
      id: call.id,
      name: call.name,
      arguments: call.arguments,
      status: live.status,
      output: live.output,
    }
  }

  return {
    id: call.id,
    name: call.name,
    arguments: call.arguments,
    status: 'pending',
    output: '',
  }
}

export function summarizeToolCall(name: string, args: unknown): string {
  const obj = typeof args === 'object' && args !== null ? (args as Record<string, unknown>) : {}
  const str = (key: string) => (typeof obj[key] === 'string' ? obj[key] : '')
  const clip = (value: string, max = 44) =>
    value.length > max ? `${value.slice(0, max)}…` : value

  switch (name) {
    case 'terminal':
      return str('command') ? `Ran ${clip(str('command'))}` : 'Terminal command'
    case 'execute_code':
      return 'Executed Python code'
    case 'read_file':
      return str('path') ? `Read ${clip(str('path'))}` : 'Read file'
    case 'write_file':
      return str('path') ? `Write ${clip(str('path'))}` : 'Write file'
    case 'patch':
      return str('path') ? `Patch ${clip(str('path'))}` : 'Patch file'
    case 'search_files':
      return str('pattern') ? `Search "${clip(str('pattern'), 34)}"` : 'Search files'
    case 'memory_read':
      return str('target') ? `Read ${str('target')}` : 'Read memory'
    case 'memory_write':
      return str('target') ? `Update ${str('target')}` : 'Update memory'
    case 'skill_view':
      return str('name') ? `View skill ${str('name')}` : 'List skills'
    case 'skill_manage':
      return `Skill ${str('action')} ${str('name')}`.trim()
    case 'session_search':
      return str('query') ? `Search sessions "${clip(str('query'), 34)}"` : 'Search sessions'
    case 'session_read':
      return 'Read past session'
    case 'session_manage':
      return `Session ${str('action') || 'manage'}`.trim()
    case 'config_read':
      return `Read ${str('scope') || 'profile'} config`
    case 'config_patch':
      return `Patch ${str('scope') || 'profile'} config`
    case 'vision_analyze':
      return str('image') ? `Analyze image ${clip(str('image'), 34)}` : 'Analyze image'
    case 'web_fetch':
      return str('url') ? `Fetch ${clip(str('url'), 40)}` : 'Fetch web page'
    case 'web_search':
      return str('query') ? `Search web "${clip(str('query'), 36)}"` : 'Web search'
    case 'notify':
      return str('title') ? `Notify "${clip(str('title'), 34)}"` : 'Send notification'
    case 'cron_manage':
      return `Cron ${str('action')} ${str('name') || str('id')}`.trim()
    case 'mcp_reload':
      return 'Reload MCP servers'
    default:
      if (name.startsWith('mcp__')) {
        const parts = name.slice(5).split('__')
        return parts.length >= 2 ? `MCP ${parts[0]} · ${parts.slice(1).join('__')}` : name
      }
      return name
  }
}

export function formatToolArgs(args: unknown): string {
  if (args === undefined || args === null) return ''
  if (typeof args === 'string') return args
  try {
    return JSON.stringify(args, null, 2)
  } catch {
    return String(args)
  }
}

export function formatToolBody(args: unknown, output: string): string {
  const sections: string[] = []
  const formattedArgs = formatToolArgs(args)
  if (formattedArgs.length > 0 && formattedArgs !== '{}') {
    sections.push(`Input:\n${formattedArgs}`)
  }
  if (output.length > 0) {
    sections.push(`Output:\n${output}`)
  }
  return sections.join('\n\n')
}
