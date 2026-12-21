import { type ReactNode, useState } from "react"

import { useProviderModels } from "@/components/ModelSelector"
import { HoverCard, HoverCardContent, HoverCardTrigger } from "@/components/ui/hover-card"
import { InputGroupButton } from "@/components/ui/input-group"
import { Separator } from "@/components/ui/separator"
import { type RunRecord, type TokenUsage } from "@/lib/api"
import { formatTurnDuration } from "@/lib/duration"

const fmtTokens = (n: number) => (n >= 10_000 ? `${(n / 1000).toFixed(1)}k` : String(n))

/** Ring that fills with the context load: last run's prompt tokens vs threshold. */
function ContextRing({
  ratio,
  size = 40,
  label = true,
}: {
  ratio: number
  size?: number
  label?: boolean
}) {
  const r = (size - 6) / 2
  const c = 2 * Math.PI * r
  const pct = Math.max(0, Math.min(1, ratio))
  const stroke = pct > 0.9 ? "stroke-destructive" : "stroke-primary"
  return (
    <div className="relative shrink-0" style={{ width: size, height: size }}>
      <svg
        width={size}
        height={size}
        viewBox={`0 0 ${size} ${size}`}
        className="block size-full -rotate-90"
      >
        <circle
          cx={size / 2}
          cy={size / 2}
          r={r}
          fill="none"
          strokeWidth={3.5}
          className="stroke-foreground/15"
        />
        <circle
          cx={size / 2}
          cy={size / 2}
          r={r}
          fill="none"
          strokeWidth={3.5}
          strokeLinecap="round"
          strokeDasharray={`${c * pct} ${c}`}
          className={`${stroke} transition-[stroke-dasharray] duration-500`}
        />
      </svg>
      {label && (
        <span className="absolute inset-0 flex items-center justify-center text-[10px] font-medium tabular-nums">
          {Math.round(pct * 100)}%
        </span>
      )}
    </div>
  )
}

function Row({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-4">
      <span
        className="text-muted-foreground"
        title="Somme des tokens de chaque appel : l'historique est renvoyé en entier à chaque tour."
      >
        {label}
      </span>
      <span className="min-w-0 truncate text-right font-medium">{value}</span>
    </div>
  )
}

/**
 * "Session info" button next to the send button: a dropdown panel with the
 * context load (last run's prompt tokens vs the compaction threshold) and
 * token/run/model totals computed client-side from the runs already fetched.
 */
export function SessionInfoButton({
  runs,
  thresholdTokens,
  compactionPercent,
  provider,
  model,
  windowOverride,
  contextTokens: serverContextTokens,
}: {
  runs: RunRecord[]
  thresholdTokens?: number | null
  /** profile.yaml `context.compaction_percent`, above the fixed threshold. */
  compactionPercent?: number | null
  /** Profile's provider + model id, to look up the reported context window. */
  provider?: string
  model?: string
  /** profile.yaml `context.context_window_tokens`, above the provider. */
  windowOverride?: number | null
  /** Server-estimated active context; absent = last run's prompt tokens. */
  contextTokens?: number
}) {
  const [open, setOpen] = useState(false)
  const modelsQuery = useProviderModels(provider ?? "")
  const contextWindow =
    windowOverride ?? modelsQuery.data?.models.find((m) => m.id === model)?.context_window ?? null
  const withUsage = runs.filter((r): r is RunRecord & { usage: TokenUsage } => !!r.usage)
  const totals = withUsage.reduce(
    (acc, r) => ({
      prompt: acc.prompt + r.usage.prompt_tokens,
      completion: acc.completion + r.usage.completion_tokens,
      cached:
        acc.cached + Math.max(r.usage.cached_tokens ?? 0, r.usage.cache_read_input_tokens ?? 0),
      cacheCreated: acc.cacheCreated + (r.usage.cache_creation_input_tokens ?? 0),
    }),
    { prompt: 0, completion: 0, cached: 0, cacheCreated: 0 },
  )
  const cacheHitRate = totals.prompt > 0 ? (totals.cached / totals.prompt) * 100 : null
  const lastFinished = [...runs].reverse().find((r) => r.status !== "running")
  // Prefer the server's active-context estimate (anchored on the latest
  // post-compaction assistant turn's real prompt_tokens + delta, and reset
  // immediately after compaction). Never read `runs.at(-1).usage`: a
  // multi-tool run sums prompt_tokens across every iteration.
  const contextTokens = serverContextTokens ?? 0
  // Gauge max mirrors the server's resolve_compaction_threshold: percent of
  // the window (override > provider) when set, else the fixed threshold
  // (default 100k; 0 disables compaction so fall back to the model window).
  const maxTokens =
    compactionPercent && contextWindow
      ? Math.max(1, Math.floor((contextWindow * compactionPercent) / 100))
      : thresholdTokens === 0
        ? (contextWindow ?? null)
        : (thresholdTokens ?? 100_000)
  const ratio = maxTokens ? contextTokens / maxTokens : 0

  return (
    <HoverCard open={open} onOpenChange={setOpen}>
      <HoverCardTrigger
        delay={150}
        closeDelay={100}
        render={
          <InputGroupButton
            type="button"
            variant="ghost"
            size="icon-sm"
            className="flex items-center justify-center rounded-full"
            aria-label="Infos de session"
            onClick={() => setOpen((o) => !o)}
          />
        }
      >
        <ContextRing ratio={ratio} size={22} label={false} />
      </HoverCardTrigger>
      <HoverCardContent side="top" align="end" className="w-72 text-xs">
        <div className="flex items-center gap-3">
          <ContextRing ratio={ratio} />
          <div className="min-w-0">
            <p className="font-medium">Contexte actuel</p>
            <p className="text-muted-foreground">
              {maxTokens != null
                ? `~${fmtTokens(contextTokens)} sur ~${fmtTokens(maxTokens)} tokens${
                    compactionPercent && contextWindow
                      ? ` (${compactionPercent} % de la fenêtre)`
                      : ""
                  }`
                : `~${fmtTokens(contextTokens)} tokens`}
            </p>
          </div>
        </div>
        <Separator className="my-2" />
        <div className="space-y-1.5">
          <Row
            label="Tokens"
            value={`${fmtTokens(totals.prompt)} in · ${fmtTokens(totals.completion)} out`}
          />
          {(totals.cached > 0 || totals.cacheCreated > 0) && (
            <Row
              label="Cache"
              value={`${fmtTokens(totals.cached)} read · ${fmtTokens(totals.cacheCreated)} created${
                cacheHitRate != null ? ` · ${cacheHitRate.toFixed(1)}% hit` : ""
              }`}
            />
          )}
          {lastFinished?.duration_ms != null && (
            <Row
              label="Dernier tour"
              value={`${formatTurnDuration(lastFinished.duration_ms)}${lastFinished.ttft_ms ? ` · TTFT ${(lastFinished.ttft_ms / 1000).toFixed(1)}s` : ""}`}
            />
          )}
        </div>
      </HoverCardContent>
    </HoverCard>
  )
}
