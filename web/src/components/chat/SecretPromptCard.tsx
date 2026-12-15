import {
  EyeIcon,
  EyeSlashIcon,
  LockKeyIcon,
  PaperPlaneRightIcon,
  WarningCircleIcon,
  XIcon,
} from "@phosphor-icons/react"
import { type FormEvent, useState } from "react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { ApiClientError, api, type PendingSecretRequest } from "@/lib/api"

function SecretPromptItem({
  runId,
  request,
  onResolved,
}: {
  runId: string
  request: PendingSecretRequest
  onResolved: (requestId: string) => void
}) {
  const [value, setValue] = useState("")
  const [revealed, setRevealed] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault()
    if (!value || busy) return
    setBusy(true)
    setError(null)
    try {
      await api.submitRunSecret(runId, request.request_id, { value })
      setValue("")
      setRevealed(false)
      onResolved(request.request_id)
    } catch (err) {
      setError(err instanceof ApiClientError ? err.message : "Failed to submit secret")
    } finally {
      setBusy(false)
    }
  }

  const handleCancel = async () => {
    if (busy) return
    setBusy(true)
    setError(null)
    try {
      await api.submitRunSecret(runId, request.request_id, { cancel: true })
      setValue("")
      setRevealed(false)
      onResolved(request.request_id)
    } catch (err) {
      setError(err instanceof ApiClientError ? err.message : "Failed to cancel secret request")
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="rounded-xl border border-amber-500/40 bg-amber-500/5 p-3 shadow-xs">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex min-w-0 items-start gap-2">
          <LockKeyIcon
            className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400"
            weight="duotone"
          />
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="text-sm font-medium text-foreground">{request.label}</span>
              <Badge variant="outline" className="font-mono text-[10px]">
                ${request.name}
              </Badge>
            </div>
            <p className="mt-0.5 text-xs text-muted-foreground">{request.description}</p>
          </div>
        </div>
      </div>

      <form
        onSubmit={handleSubmit}
        className="mt-2.5 flex flex-col gap-2 sm:flex-row sm:items-center"
      >
        <div className="relative min-w-0 flex-1">
          <Input
            type={revealed ? "text" : "password"}
            value={value}
            onChange={(e) => setValue(e.target.value)}
            placeholder={`Enter ${request.label}`}
            autoComplete="off"
            spellCheck={false}
            autoCapitalize="off"
            autoCorrect="off"
            disabled={busy}
            className="pr-9 font-mono text-base md:text-sm"
            aria-label={request.label}
          />
          <Button
            type="button"
            variant="ghost"
            size="icon-xs"
            className="absolute top-1/2 right-1.5 -translate-y-1/2 text-muted-foreground"
            onClick={() => setRevealed((r) => !r)}
            aria-label={revealed ? "Hide secret" : "Show secret"}
            tabIndex={-1}
          >
            {revealed ? <EyeSlashIcon className="size-3.5" /> : <EyeIcon className="size-3.5" />}
          </Button>
        </div>

        <div className="flex shrink-0 items-center justify-end gap-1.5">
          <Button type="button" variant="outline" size="sm" disabled={busy} onClick={handleCancel}>
            <XIcon className="size-3.5" />
            <span>Cancel</span>
          </Button>
          <Button type="submit" size="sm" disabled={busy || !value}>
            <PaperPlaneRightIcon className="size-3.5" />
            <span>Provide</span>
          </Button>
        </div>
      </form>

      <div className="mt-2 flex flex-wrap items-center justify-between gap-2 text-[11px] text-muted-foreground">
        <span>
          Delivered server-side for this run only — never sent to the LLM or saved in chat.
        </span>
        {error && (
          <span className="inline-flex items-center gap-1 text-destructive">
            <WarningCircleIcon className="size-3.5" />
            {error}
          </span>
        )}
      </div>
    </div>
  )
}

export function SecretPromptBar({
  runId,
  requests,
  onResolved,
}: {
  runId: string | null
  requests: PendingSecretRequest[]
  onResolved: (requestId: string) => void
}) {
  if (!runId || requests.length === 0) return null

  return (
    <div className="mx-auto w-full max-w-3xl shrink-0 space-y-2 px-4 pb-2 md:px-6">
      {requests.map((req) => (
        <SecretPromptItem
          key={req.request_id}
          runId={runId}
          request={req}
          onResolved={onResolved}
        />
      ))}
    </div>
  )
}
