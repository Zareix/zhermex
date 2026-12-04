import {
  BellIcon,
  BookOpenIcon,
  BrainIcon,
  ClockIcon,
  CodeIcon,
  EyeIcon,
  FileTextIcon,
  GearIcon,
  GlobeIcon,
  MagnifyingGlassIcon,
  PlugsConnectedIcon,
  TerminalIcon,
  WrenchIcon,
} from "@phosphor-icons/react"
import { useMemo, useRef } from "react"
import { ThinkingOrb, type OrbState } from "thinking-orbs"

import { HighlightedCodeBlock } from "@/components/MarkdownMessage"
import {
  Trace,
  TraceCollapsible,
  TraceCollapsibleContent,
  TraceCollapsibleTrigger,
  TraceIcon,
  TraceLine,
  TraceTitle,
} from "@/components/ui/trace"

function toolIconFor(name: string) {
  switch (name) {
    case "terminal":
      return <TerminalIcon />
    case "execute_code":
      return <CodeIcon />
    case "read_file":
    case "write_file":
    case "patch":
      return <FileTextIcon />
    case "search_files":
    case "session_search":
    case "session_read":
      return <MagnifyingGlassIcon />
    case "memory_read":
    case "memory_write":
      return <BrainIcon weight="duotone" />
    case "skill_view":
    case "skill_manage":
      return <BookOpenIcon />
    case "config_read":
    case "config_patch":
      return <GearIcon />
    case "vision_analyze":
      return <EyeIcon />
    case "web_fetch":
    case "web_search":
      return <GlobeIcon />
    case "notify":
      return <BellIcon />
    case "cron_manage":
      return <ClockIcon />
    case "mcp_reload":
      return <PlugsConnectedIcon />
    default:
      return name.startsWith("mcp__") ? <PlugsConnectedIcon /> : <WrenchIcon />
  }
}

/** Orb animation while the tool runs, echoing toolIconFor's categories. */
function orbStateFor(name: string): OrbState {
  switch (name) {
    case "terminal":
    case "execute_code":
      return "solving"
    case "web_fetch":
    case "web_search":
    case "mcp_reload":
      return "searching"
    case "write_file":
    case "patch":
    case "notify":
      return "shaping"
    case "read_file":
    case "search_files":
    case "memory_read":
    case "memory_write":
    case "skill_view":
    case "skill_manage":
    case "config_read":
    case "config_patch":
    case "session_search":
    case "session_read":
      return "searching"
    case "cron_manage":
      return "breathing"
    default:
      return name.startsWith("mcp__") ? "working" : "searching"
  }
}

function summarizeToolCall(name: string, args: unknown): string {
  const obj = typeof args === "object" && args !== null ? (args as Record<string, unknown>) : {}
  const str = (key: string) => (typeof obj[key] === "string" ? obj[key] : "")
  const clip = (s: string, max = 56) => (s.length > max ? `${s.slice(0, max)}...` : s)

  switch (name) {
    case "terminal":
      return str("command") ? `Ran ${clip(str("command"))}` : "Terminal command"
    case "execute_code":
      return "Executed Python code"
    case "read_file":
      return str("path") ? `Read ${clip(str("path"))}` : "Read file"
    case "write_file":
      return str("path") ? `Write ${clip(str("path"))}` : "Write file"
    case "patch":
      return str("path") ? `Patch ${clip(str("path"))}` : "Patch file"
    case "search_files":
      return str("pattern") ? `Search "${clip(str("pattern"), 40)}"` : "Search files"
    case "memory_read":
      return str("target") ? `Read ${str("target")}` : "Read memory"
    case "memory_write":
      return str("target") ? `Update ${str("target")}` : "Update memory"
    case "skill_view":
      return str("name") ? `View skill ${str("name")}` : "List skills"
    case "skill_manage":
      return `Skill ${str("action")} ${str("name")}`.trim()
    case "session_search":
      return str("query") ? `Search sessions "${clip(str("query"), 40)}"` : "Search sessions"
    case "session_read":
      return "Read past session"
    case "config_read":
      return `Read ${str("scope") || "profile"} config`
    case "config_patch":
      return `Patch ${str("scope") || "profile"} config`
    case "vision_analyze":
      return str("image") ? `Analyze image ${clip(str("image"), 40)}` : "Analyze image"
    case "web_fetch":
      return str("url") ? `Fetch ${clip(str("url"), 48)}` : "Fetch web page"
    case "web_search":
      return str("query") ? `Search web "${clip(str("query"), 44)}"` : "Web search"
    case "notify":
      return str("title") ? `Notify "${clip(str("title"), 40)}"` : "Send notification"
    case "cron_manage":
      return `Cron ${str("action")} ${str("name") || str("id")}`.trim()
    case "mcp_reload":
      return "Reload MCP servers"
    default:
      if (name.startsWith("mcp__")) {
        const parts = name.slice(5).split("__")
        return parts.length >= 2 ? `MCP ${parts[0]} · ${parts.slice(1).join("__")}` : name
      }
      return name
  }
}

export function ToolCallTrace({
  name,
  args,
  output,
  status,
  animate,
}: {
  name: string
  args: unknown
  output?: string
  status?: "running" | "done" | "error"
  /** True when this row replaces the live streaming block (just-committed turn). */
  animate?: boolean
}) {
  const formattedArgs = useMemo(() => {
    try {
      return JSON.stringify(args ?? {}, null, 2)
    } catch {
      return "[unserializable args]"
    }
  }, [args])

  // Animate the icon swap only on a live running->finished transition or when
  // the row replaces the live streaming block (fresh instance from the commit),
  // not when rendering finished tool calls straight from history.
  const wasRunningRef = useRef(false)
  const justFinished = wasRunningRef.current && status !== "running"
  wasRunningRef.current = status === "running"
  const animated = (justFinished || animate === true) && status !== "running"

  const traceStatus = status === "running" ? "running" : status === "error" ? "error" : undefined

  return (
    <Trace>
      <TraceCollapsible defaultOpen={false}>
        <TraceCollapsibleTrigger>
          <TraceLine status={traceStatus}>
            <TraceIcon>
              {status === "running" ? (
                <ThinkingOrb state={orbStateFor(name)} size={20} />
              ) : (
                <span
                  className={animated ? "animate-in duration-300 zoom-in-50 fade-in" : undefined}
                >
                  {toolIconFor(name)}
                </span>
              )}
            </TraceIcon>
            <TraceTitle>{summarizeToolCall(name, args)}</TraceTitle>
          </TraceLine>
        </TraceCollapsibleTrigger>
        <TraceCollapsibleContent className="space-y-2">
          <HighlightedCodeBlock
            code={formattedArgs}
            language="json"
            title={`${name} · input`}
            wrap
            contentClassName="max-h-48"
          />
          {output !== undefined && output.length > 0 && (
            <HighlightedCodeBlock
              code={output}
              language="ansi"
              title={status === "error" ? "error" : "output"}
              variant={status === "error" ? "destructive" : "default"}
              wrap
              isIncomplete={status === "running"}
              contentClassName="max-h-64"
            />
          )}
        </TraceCollapsibleContent>
      </TraceCollapsible>
    </Trace>
  )
}
