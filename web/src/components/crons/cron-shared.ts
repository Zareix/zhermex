import type { CronKind, CronNotifyPolicy } from "@/lib/api"

export const SCHEDULE_PRESETS = [
  { label: "Every 15 min", value: "*/15 * * * *" },
  { label: "Hourly", value: "0 * * * *" },
  { label: "Daily 08:00", value: "0 8 * * *" },
  { label: "Weekdays 09:00", value: "0 9 * * 1-5" },
]

export const KIND_ITEMS: Record<CronKind, string> = {
  prompt: "Prompt (Agent run)",
  script: "Script (Shell · 0 tokens)",
  code: "Code (Issues · 0 tokens)",
}

export const NOTIFY_ITEMS: Record<CronNotifyPolicy, string> = {
  never: "Never",
  on_error: "On error only",
  on_output: "On non-empty output or error",
  always: "Always",
}

export function formatIso(iso: string | null, timeZone?: string | null): string {
  if (!iso) return "—"
  try {
    return new Date(iso).toLocaleString(undefined, {
      month: "short",
      day: "numeric",
      hour: "2-digit",
      minute: "2-digit",
      ...(timeZone ? { timeZone } : {}),
    })
  } catch {
    return iso
  }
}

export function statusVariant(
  status: string | null,
): "default" | "secondary" | "destructive" | "outline" {
  if (status === "failed") return "destructive"
  if (status === "running") return "default"
  if (status === "skipped") return "outline"
  return "secondary"
}
