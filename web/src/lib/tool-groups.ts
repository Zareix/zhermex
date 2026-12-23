import { type MessageRecord, type SessionCompactionRecord } from "@/lib/api"
import { type LiveToolCall } from "@/lib/stream"

export type ToolGroupStep =
  | {
      kind: "thinking"
      id: string
      text: string
      streaming?: boolean
    }
  | {
      kind: "tool_call"
      id: string
      name: string
      arguments: unknown
      live?: LiveToolCall
    }

export type ChatTimelineItem =
  | {
      kind: "message"
      id: string
      message: MessageRecord
      omitToolCalls: boolean
      omitThinking: boolean
    }
  | {
      kind: "tool_group"
      /** Stable key anchored on the first tool call ID so open state survives commits. */
      id: string
      steps: ToolGroupStep[]
      toolCount: number
      /** Last committed assistant message absorbed into this group (for turn duration lookup). */
      lastMessageId: string | null
    }
  | {
      kind: "compaction"
      id: string
      compaction: SessionCompactionRecord
    }

export interface BuildChatTimelineResult {
  items: ChatTimelineItem[]
}

function hasVisibleAssistantReply(msg: MessageRecord): boolean {
  return msg.parts.some(
    (p) =>
      (p.type === "text" && p.text.length > 0) ||
      p.type === "attachment" ||
      p.type === "image_url" ||
      p.type === "embed_url",
  )
}

/**
 * Projects a flat message list into timeline items, coalescing consecutive
 * tool-calling assistant turns (including parallel tool calls and active live
 * uncommitted tools) into a single collapsible group without crossing user
 * messages, visible assistant replies, or compaction checkpoints.
 */
export function buildChatTimeline({
  messages,
  compactionsAfterMessage,
  liveUncommittedTools = [],
  liveThinking = "",
  includeLiveActivity = false,
}: {
  messages: MessageRecord[]
  compactionsAfterMessage: Map<string, SessionCompactionRecord[]>
  liveUncommittedTools?: LiveToolCall[]
  liveThinking?: string
  /** Absorb live thinking/tools into the trailing tool group while the run is active. */
  includeLiveActivity?: boolean
}): BuildChatTimelineResult {
  const items: ChatTimelineItem[] = []
  let pendingSteps: ToolGroupStep[] = []
  let pendingFirstToolId: string | null = null
  let pendingToolCount = 0
  let pendingLastMessageId: string | null = null

  const flushGroup = () => {
    const firstStepId =
      pendingFirstToolId ?? pendingSteps.find((step) => step.kind === "thinking")?.id ?? null
    if (pendingSteps.length === 0 || !firstStepId) {
      pendingSteps = []
      pendingFirstToolId = null
      pendingToolCount = 0
      pendingLastMessageId = null
      return
    }
    items.push({
      kind: "tool_group",
      id: `tool-group-${firstStepId}`,
      steps: pendingSteps,
      toolCount: pendingToolCount,
      lastMessageId: pendingLastMessageId,
    })
    pendingSteps = []
    pendingFirstToolId = null
    pendingToolCount = 0
    pendingLastMessageId = null
  }

  const emitCompactions = (messageId: string) => {
    const checkpoints = compactionsAfterMessage.get(messageId)
    if (!checkpoints || checkpoints.length === 0) return
    flushGroup()
    for (const compaction of checkpoints) {
      items.push({ kind: "compaction", id: `compaction-${compaction.id}`, compaction })
    }
  }

  for (const msg of messages) {
    if (msg.role === "tool" || msg.role === "system") {
      emitCompactions(msg.id)
      continue
    }

    if (msg.role === "user") {
      flushGroup()
      items.push({
        kind: "message",
        id: msg.id,
        message: msg,
        omitToolCalls: false,
        omitThinking: false,
      })
      emitCompactions(msg.id)
      continue
    }

    // Assistant message
    const toolCalls = msg.parts.filter(
      (p): p is Extract<typeof p, { type: "tool_call" }> => p.type === "tool_call",
    )
    const thinking = msg.parts
      .filter((p): p is Extract<typeof p, { type: "thinking" }> => p.type === "thinking")
      .map((p) => p.text)
      .join("\n")
    const hasReply = hasVisibleAssistantReply(msg)

    if (toolCalls.length > 0) {
      if (thinking) {
        pendingSteps.push({ kind: "thinking", id: `thinking-${msg.id}`, text: thinking })
      }
      for (const tc of toolCalls) {
        if (!pendingFirstToolId) pendingFirstToolId = tc.id
        pendingToolCount += 1
        pendingSteps.push({
          kind: "tool_call",
          id: tc.id,
          name: tc.name,
          arguments: tc.arguments,
        })
      }
      pendingLastMessageId = msg.id

      if (hasReply) {
        flushGroup()
        items.push({
          kind: "message",
          id: msg.id,
          message: msg,
          omitToolCalls: true,
          omitThinking: Boolean(thinking),
        })
      }
      emitCompactions(msg.id)
      continue
    }

    // Assistant message with no tool calls
    flushGroup()
    items.push({
      kind: "message",
      id: msg.id,
      message: msg,
      omitToolCalls: false,
      omitThinking: false,
    })
    emitCompactions(msg.id)
  }

  if (includeLiveActivity && (liveThinking || liveUncommittedTools.length > 0)) {
    if (liveThinking) {
      pendingSteps.push({
        kind: "thinking",
        id: "live-thinking",
        text: liveThinking,
        streaming: true,
      })
    }
    for (const tc of liveUncommittedTools) {
      if (!pendingFirstToolId) pendingFirstToolId = tc.id
      pendingToolCount += 1
      pendingSteps.push({
        kind: "tool_call",
        id: tc.id,
        name: tc.name,
        arguments: tc.arguments,
        live: tc,
      })
    }
  }

  flushGroup()

  return { items }
}

type ToolCategory = "reads" | "edits" | "searches" | "commands" | "fetches" | "other"

function categorizeTool(name: string): ToolCategory {
  switch (name) {
    case "read_file":
      return "reads"
    case "write_file":
    case "patch":
      return "edits"
    case "search_files":
    case "web_search":
    case "session_search":
      return "searches"
    case "terminal":
    case "execute_code":
      return "commands"
    case "web_fetch":
      return "fetches"
    default:
      return "other"
  }
}

function formatCategoryClause(category: ToolCategory, count: number): string {
  switch (category) {
    case "reads":
      return count === 1 ? "read a file" : `read ${count} files`
    case "edits":
      return count === 1 ? "edited a file" : `edited ${count} files`
    case "searches":
      return count === 1 ? "ran a search" : `ran ${count} searches`
    case "commands":
      return count === 1 ? "ran a command" : `ran ${count} commands`
    case "fetches":
      return count === 1 ? "fetched a page" : `fetched ${count} pages`
    case "other":
      return count === 1 ? "made a tool call" : `made ${count} tool calls`
  }
}

function capitalize(s: string): string {
  return s ? s[0].toUpperCase() + s.slice(1) : s
}

/**
 * Generates a compact, human-readable summary for a group of 2+ completed tool calls,
 * e.g. "Read a file and made 2 tool calls", "Read 3 files", or "Used 4 tools".
 */
export function summarizeToolGroupNames(names: string[]): string {
  if (names.length === 0) return "Used 0 tools"
  const order: ToolCategory[] = ["reads", "edits", "searches", "commands", "fetches", "other"]
  const counts = new Map<ToolCategory, number>()
  for (const name of names) {
    const cat = categorizeTool(name)
    counts.set(cat, (counts.get(cat) ?? 0) + 1)
  }

  const present = order.filter((cat) => (counts.get(cat) ?? 0) > 0)
  if (present.length === 1) {
    const only = present[0]
    if (only === "other") return `Used ${names.length} tools`
    return capitalize(formatCategoryClause(only, counts.get(only)!))
  }
  if (present.length === 2) {
    const first = formatCategoryClause(present[0], counts.get(present[0])!)
    const second = formatCategoryClause(present[1], counts.get(present[1])!)
    return capitalize(`${first} and ${second}`)
  }
  return `Used ${names.length} tools`
}
