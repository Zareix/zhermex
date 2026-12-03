import { ObservabilityTab } from "@/components/ObservabilityTab"

export function StatsPage() {
  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-4 pb-[max(1rem,env(safe-area-inset-bottom))] md:p-6">
      <div className="mx-auto max-w-4xl space-y-4">
        <div>
          <h1 className="text-lg font-semibold tracking-tight md:text-xl">Usage & Health</h1>
          <p className="text-xs text-muted-foreground">
            Token usage, run history and server health at a glance.
          </p>
        </div>
        <ObservabilityTab />
      </div>
    </div>
  )
}
