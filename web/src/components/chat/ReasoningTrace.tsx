import { BrainIcon } from "@phosphor-icons/react"
import { ThinkingOrb } from "thinking-orbs"

import {
  Trace,
  TraceCollapsible,
  TraceCollapsibleContent,
  TraceCollapsibleTrigger,
  TraceIcon,
  TraceLine,
  TraceTitle,
} from "@/components/ui/trace"

export function ReasoningTraceItem({
  text,
  streaming = false,
}: {
  text: string
  streaming?: boolean
}) {
  return (
    <TraceCollapsible defaultOpen={false}>
      <TraceCollapsibleTrigger>
        <TraceLine status={streaming ? "running" : undefined}>
          <TraceIcon>
            {streaming ? (
              <ThinkingOrb state="composing" size={20} />
            ) : (
              <BrainIcon weight="duotone" />
            )}
          </TraceIcon>
          <TraceTitle>{streaming ? "Thinking" : "Thought"}</TraceTitle>
        </TraceLine>
      </TraceCollapsibleTrigger>
      <TraceCollapsibleContent className="font-mono text-xs whitespace-pre-wrap">
        {text}
      </TraceCollapsibleContent>
    </TraceCollapsible>
  )
}

export function ReasoningTrace({ text, streaming = false }: { text: string; streaming?: boolean }) {
  return (
    <Trace>
      <ReasoningTraceItem text={text} streaming={streaming} />
    </Trace>
  )
}
