import {
  BellIcon,
  BookOpenIcon,
  BrainIcon,
  CheckCircleIcon,
  ClockIcon,
  CodeIcon,
  EyeIcon,
  FileTextIcon,
  GearIcon,
  GlobeIcon,
  KeyIcon,
  LockKeyIcon,
  MagnifyingGlassIcon,
  PlugsConnectedIcon,
  TerminalIcon,
  WarningCircleIcon,
  WrenchIcon,
} from "@phosphor-icons/react"
import { useMemo } from "react"
import { ThinkingOrb, type OrbState } from "thinking-orbs"

import { ReasoningTraceItem } from "@/components/chat/ReasoningTrace"
import { HighlightedCodeBlock } from "@/components/MarkdownMessage"
import {
  Trace,
  TraceCollapsible,
  TraceCollapsibleContent,
  TraceCollapsibleTrigger,
  TraceDescription,
  TraceIcon,
  TraceLine,
  TraceTitle,
} from "@/components/ui/trace"
import { summarizeToolGroupNames } from "@/lib/tool-groups"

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
    case "request_secret":
      return <LockKeyIcon weight="duotone" />
    case "secret_manage":
      return <KeyIcon />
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
    case "request_secret":
      return "breathing"
    case "secret_manage":
      return "shaping"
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
    case "request_secret":
      return str("label") ? `Request secret: ${clip(str("label"), 40)}` : "Request secret"
    case "secret_manage":
      if (str("action") === "search" && str("query")) {
        return `Search secrets "${clip(str("query"), 40)}"`
      }
      return `Secret ${str("action")} ${str("name")}`.trim()
    default:
      if (name.startsWith("mcp__")) {
        const parts = name.slice(5).split("__")
        return parts.length >= 2 ? `MCP ${parts[0]} · ${parts.slice(1).join("__")}` : name
      }
      return name
  }
}

export type ToolCallStatus = "running" | "done" | "error"

export type ResolvedToolGroupStep =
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
      args: unknown
      output?: string
      status?: ToolCallStatus
    }

export function ToolCallTraceItem({
  name,
  args,
  output,
  status,
}: {
  name: string
  args: unknown
  output?: string
  status?: ToolCallStatus
}) {
  const formattedArgs = useMemo(() => {
    try {
      return JSON.stringify(args ?? {}, null, 2)
    } catch {
      return "[unserializable args]"
    }
  }, [args])

  const traceStatus = status === "running" ? "running" : status === "error" ? "error" : undefined

  return (
    <TraceCollapsible defaultOpen={false}>
      <TraceCollapsibleTrigger>
        <TraceLine status={traceStatus}>
          <TraceIcon>
            {status === "running" ? (
              <ThinkingOrb state={orbStateFor(name)} size={20} />
            ) : (
              toolIconFor(name)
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
  )
}

export function ToolCallTrace({
  name,
  args,
  output,
  status,
}: {
  name: string
  args: unknown
  output?: string
  status?: ToolCallStatus
}) {
  return (
    <Trace>
      <ToolCallTraceItem name={name} args={args} output={output} status={status} />
    </Trace>
  )
}

/**
 * Chain-of-thought style collapsible group built on shadcn/ui's `Trace` primitives.
 * A lone step renders flat; thinking + tools (or 2+ tools) fold under a single
 * collapsed-by-default summary line so reasoning never reads as a separate node.
 */
export function ToolCallGroupTrace({ steps }: { steps: ResolvedToolGroupStep[] }) {
  const toolSteps = useMemo(
    () =>
      steps.filter(
        (s): s is Extract<ResolvedToolGroupStep, { kind: "tool_call" }> => s.kind === "tool_call",
      ),
    [steps],
  )

  if (toolSteps.length === 0 || steps.length <= 1) {
    return (
      <Trace>
        {steps.map((step) =>
          step.kind === "thinking" ? (
            <ReasoningTraceItem key={step.id} text={step.text} streaming={step.streaming} />
          ) : (
            <ToolCallTraceItem
              key={step.id}
              name={step.name}
              args={step.args}
              output={step.output}
              status={step.status}
            />
          ),
        )}
      </Trace>
    )
  }

  const runningTools = toolSteps.filter((t) => t.status === "running")
  const errorCount = toolSteps.filter((t) => t.status === "error").length
  const completedCount = toolSteps.length - runningTools.length
  const isRunning = runningTools.length > 0
  const activeTool = runningTools.at(-1)

  const groupStatus: "running" | "error" | undefined = isRunning
    ? "running"
    : errorCount > 0
      ? "error"
      : undefined

  const title = isRunning
    ? runningTools.length === 1 && activeTool
      ? summarizeToolCall(activeTool.name, activeTool.args)
      : `Running ${runningTools.length} tools`
    : toolSteps.length === 1
      ? summarizeToolCall(toolSteps[0].name, toolSteps[0].args)
      : summarizeToolGroupNames(toolSteps.map((t) => t.name))

  const description = isRunning
    ? toolSteps.length > 1
      ? `${completedCount}/${toolSteps.length} tools`
      : undefined
    : errorCount > 0
      ? `${errorCount} failed`
      : undefined

  return (
    <Trace>
      <TraceCollapsible defaultOpen={false}>
        <TraceCollapsibleTrigger>
          <TraceLine status={groupStatus}>
            <TraceIcon>
              {isRunning && activeTool ? (
                <ThinkingOrb state={orbStateFor(activeTool.name)} size={20} />
              ) : errorCount > 0 ? (
                <WarningCircleIcon />
              ) : (
                <CheckCircleIcon />
              )}
            </TraceIcon>
            <TraceTitle>{title}</TraceTitle>
            {description && <TraceDescription>{description}</TraceDescription>}
          </TraceLine>
        </TraceCollapsibleTrigger>
        <TraceCollapsibleContent keepMounted>
          <Trace>
            {steps.map((step) =>
              step.kind === "thinking" ? (
                <ReasoningTraceItem key={step.id} text={step.text} streaming={step.streaming} />
              ) : (
                <ToolCallTraceItem
                  key={step.id}
                  name={step.name}
                  args={step.args}
                  output={step.output}
                  status={step.status}
                />
              ),
            )}
          </Trace>
        </TraceCollapsibleContent>
      </TraceCollapsible>
    </Trace>
  )
}
