import { FloppyDiskIcon } from "@phosphor-icons/react"

import { Button } from "@/components/ui/button"

export function SettingsSaveBar({
  isDirty,
  isSaving,
  onReset,
  label,
}: {
  isDirty: boolean
  isSaving: boolean
  onReset?: () => void
  label: string
}) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
      {isDirty ? (
        <div className="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
          <span className="size-2 rounded-full bg-primary" aria-hidden="true" />
          <span>Unsaved changes</span>
        </div>
      ) : (
        <div />
      )}
      <div className="flex items-center gap-2">
        {isDirty && onReset && (
          <Button type="button" variant="ghost" size="sm" onClick={onReset} disabled={isSaving}>
            Reset
          </Button>
        )}
        <Button type="submit" size="sm" disabled={isSaving}>
          <FloppyDiskIcon className="size-4" />
          <span>{isSaving ? "Saving..." : label}</span>
        </Button>
      </div>
    </div>
  )
}
