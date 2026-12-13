import { ArrowsInLineVerticalIcon } from "@phosphor-icons/react"
import { useState } from "react"

import { MarkdownMessage } from "@/components/MarkdownMessage"
import { Button } from "@/components/ui/button"
import { Marker, MarkerContent } from "@/components/ui/marker"
import { MessageScrollerItem } from "@/components/ui/message-scroller"
import {
  ResponsiveDialog,
  ResponsiveDialogContent,
  ResponsiveDialogDescription,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
} from "@/components/ui/responsive-dialog"
import { type SessionCompactionRecord } from "@/lib/api"

/**
 * Conversation checkpoint rendered via shadcn/ui AI Elements (`Marker`
 * `variant="separator"`) at the exact point where context compaction occurred.
 */
export function CompactionCheckpoint({
  compaction,
  summary,
}: {
  compaction: SessionCompactionRecord
  /** Latest persisted summary, shown in a dialog when inspected. */
  summary?: string | null
}) {
  const [open, setOpen] = useState(false)
  const label =
    compaction.compacted_messages > 0
      ? `Contexte compacté · ${compaction.compacted_messages} messages`
      : "Contexte compacté"

  return (
    <MessageScrollerItem messageId={`compaction-${compaction.id}`} className="py-2">
      <Marker variant="separator" className="text-xs">
        <MarkerContent className="inline-flex items-center gap-2">
          <ArrowsInLineVerticalIcon weight="duotone" className="size-3.5 shrink-0" />
          <span>{label}</span>
          {summary && (
            <Button
              type="button"
              size="xs"
              variant="outline"
              aria-label="Voir le résumé de compaction"
              onClick={() => setOpen(true)}
            >
              Résumé
            </Button>
          )}
        </MarkerContent>
      </Marker>

      {summary && (
        <ResponsiveDialog open={open} onOpenChange={setOpen}>
          <ResponsiveDialogContent className="max-h-[80dvh] overflow-y-auto sm:max-w-2xl">
            <ResponsiveDialogHeader>
              <ResponsiveDialogTitle>Résumé de compaction</ResponsiveDialogTitle>
              <ResponsiveDialogDescription>
                {compaction.compacted_messages > 0
                  ? `${compaction.compacted_messages} messages précédents condensés dans le contexte actif.`
                  : "Résumé injecté dans le contexte actif des tours suivants."}
              </ResponsiveDialogDescription>
            </ResponsiveDialogHeader>
            <div className="mt-2 text-sm">
              <MarkdownMessage content={summary} />
            </div>
          </ResponsiveDialogContent>
        </ResponsiveDialog>
      )}
    </MessageScrollerItem>
  )
}
