import { CheckIcon, ClockIcon, PlusIcon, WarningCircleIcon } from "@phosphor-icons/react"
import { useQuery } from "@tanstack/react-query"
import { useState } from "react"

import { CronCard } from "@/components/crons/CronCard"
import { CronFormDialog } from "@/components/crons/CronFormDialog"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty"
import { Skeleton } from "@/components/ui/skeleton"
import { type CronRecord, api } from "@/lib/api"

export function CronsPage() {
  const [dialogOpen, setDialogOpen] = useState(false)
  const [formSession, setFormSession] = useState(0)
  const [editing, setEditing] = useState<CronRecord | null>(null)
  const [statusMsg, setStatusMsg] = useState<string | null>(null)
  const [errorMsg, setErrorMsg] = useState<string | null>(null)

  const cronsQuery = useQuery({
    queryKey: ["crons"],
    queryFn: api.listCrons,
    refetchInterval: 10_000,
  })

  const configQuery = useQuery({
    queryKey: ["config"],
    queryFn: api.getConfig,
    staleTime: 60_000,
  })

  const flashSuccess = (msg: string) => {
    setErrorMsg(null)
    setStatusMsg(msg)
    setTimeout(() => setStatusMsg(null), 3500)
  }

  const crons = cronsQuery.data ?? []
  const notifiers = configQuery.data?.notifiers ?? []

  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-4 pb-[max(1rem,env(safe-area-inset-bottom))] md:p-6">
      <div className="mx-auto max-w-4xl space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h1 className="text-lg font-semibold tracking-tight md:text-xl">Crons</h1>
            <p className="text-xs text-muted-foreground">
              Scheduled agent prompts (with zero-token preflight checks) and direct shell scripts.
            </p>
          </div>
          <Button
            size="sm"
            onClick={() => {
              setEditing(null)
              setFormSession((n) => n + 1)
              setDialogOpen(true)
            }}
          >
            <PlusIcon className="size-4" />
            <span>New cron</span>
          </Button>
        </div>

        {errorMsg && (
          <Alert variant="destructive">
            <WarningCircleIcon className="size-4" />
            <AlertDescription>{errorMsg}</AlertDescription>
          </Alert>
        )}
        {statusMsg && (
          <Alert>
            <CheckIcon className="size-4" />
            <AlertDescription>{statusMsg}</AlertDescription>
          </Alert>
        )}

        {cronsQuery.isLoading ? (
          <div className="space-y-3">
            <Skeleton className="h-32 w-full rounded-xl" />
            <Skeleton className="h-32 w-full rounded-xl" />
          </div>
        ) : crons.length === 0 ? (
          <Card>
            <CardContent className="py-10">
              <Empty className="border-0">
                <EmptyHeader>
                  <EmptyMedia variant="icon">
                    <ClockIcon className="size-5" />
                  </EmptyMedia>
                  <EmptyTitle>No scheduled crons yet</EmptyTitle>
                  <EmptyDescription>
                    Create a prompt job with preflight gating or a zero-token shell script.
                  </EmptyDescription>
                </EmptyHeader>
              </Empty>
            </CardContent>
          </Card>
        ) : (
          <div className="space-y-3">
            {crons.map((cron) => (
              <CronCard
                key={cron.id}
                cron={cron}
                onEdit={() => {
                  setEditing(cron)
                  setFormSession((n) => n + 1)
                  setDialogOpen(true)
                }}
                onFlash={flashSuccess}
                onError={(msg) => {
                  setStatusMsg(null)
                  setErrorMsg(msg)
                }}
              />
            ))}
          </div>
        )}

        <CronFormDialog
          open={dialogOpen}
          onOpenChange={setDialogOpen}
          formSession={formSession}
          editing={editing}
          notifiers={notifiers}
          onSaved={flashSuccess}
        />
      </div>
    </div>
  )
}
