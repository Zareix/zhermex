import { useEffect, useRef } from "react"

import { ProfileBotAvatar } from "@/components/ProfileBotAvatar"
import { useActiveProfile } from "@/lib/useProfiles"

/**
 * Paints the active profile's (frozen) bot into the favicon: an offscreen
 * paused <BotAvatar>, its canvas turned into a PNG data URL.
 */
export function ProfileFavicon() {
  const activeProfile = useActiveProfile()

  const canvasRef = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    if (!activeProfile) return
    const read = () => {
      const src = canvasRef.current
      const link = document.querySelector<HTMLLinkElement>('link[rel="icon"]')
      if (!src || !link) return
      // The bot leaves headroom for its hops: zoom in and re-centre on the
      // body (its centre sits 10 % of the box below the canvas centre) so it
      // fills the favicon like other sites' icons do.
      const zoom = 1.3
      const out = document.createElement("canvas")
      out.width = out.height = 64
      const ctx = out.getContext("2d")
      if (!ctx) return
      const dw = src.width / zoom
      const dh = src.height / zoom
      ctx.drawImage(src, (src.width - dw) / 2, 0.6 * src.height - dh / 2, dw, dh, 0, 0, 64, 64)
      link.type = "image/png"
      link.href = out.toDataURL("image/png")
    }
    // fabric's fur bakes on idle time: read once now, once after the bake.
    read()
    const late = setTimeout(read, 1_000)
    return () => clearTimeout(late)
  }, [activeProfile])

  if (!activeProfile) return null
  return (
    <div aria-hidden style={{ position: "fixed", left: -9999, top: 0 }}>
      <ProfileBotAvatar profile={activeProfile} size={64} paused ref={canvasRef} />
    </div>
  )
}
