import { ArrowClockwiseIcon } from "@phosphor-icons/react"
import { useEffect, useState } from "react"

import { Alert, AlertAction, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import type { DesktopUpdateStatus } from "@/lib/desktop"

/**
 * Desktop auto-update banner (issue #23): reflects the electron-updater state
 * pushed by the Electron shell. The update is downloaded in the background;
 * the only user action offered is "Restart to update" once ready.
 */
export function UpdateBanner() {
  const [status, setStatus] = useState<DesktopUpdateStatus | null>(null)

  useEffect(() => {
    const bridge = window.zhermexDesktop
    if (!bridge?.getUpdateStatus) return
    let mounted = true
    bridge.getUpdateStatus().then((s) => {
      if (mounted) setStatus(s)
    })
    const unsubscribe = bridge.onUpdateStatus((s) => {
      if (mounted) setStatus(s)
    })
    return () => {
      mounted = false
      unsubscribe()
    }
  }, [])

  if (!status || status.state === "idle") return null

  return (
    <Alert className="rounded-none border-x-0 border-t-0">
      <ArrowClockwiseIcon weight="fill" />
      <AlertTitle>
        {status.state === "available"
          ? `Update to v${status.version} available — downloading in the background`
          : status.state === "downloading"
            ? `Downloading update to v${status.version}… ${status.percent}%`
            : `Update to v${status.version} ready`}
      </AlertTitle>
      {status.state === "downloading" && (
        <AlertDescription>The update is applied automatically on next app quit.</AlertDescription>
      )}
      {status.state === "downloaded" && (
        <>
          <AlertDescription>Quit and relaunch to apply the update.</AlertDescription>
          <AlertAction>
            <Button size="sm" onClick={() => window.zhermexDesktop?.installUpdate()}>
              Restart to update
            </Button>
          </AlertAction>
        </>
      )}
    </Alert>
  )
}
