import { BrainIcon, PlusIcon } from "@phosphor-icons/react"
import { Link, useNavigate } from "@tanstack/react-router"

import { Button } from "@/components/ui/button"
import { Separator } from "@/components/ui/separator"
import { SidebarTrigger } from "@/components/ui/sidebar"

export function MobileHeader() {
  const navigate = useNavigate()
  return (
    <header className="flex h-12 shrink-0 items-center justify-between border-b border-border bg-background/95 px-3 backdrop-blur-sm md:hidden">
      <div className="flex items-center gap-2">
        <SidebarTrigger />
        <Separator orientation="vertical" className="h-4" />
        <Link to="/" className="flex items-center gap-2 text-sm font-semibold tracking-tight">
          <div className="flex size-6 items-center justify-center rounded-md bg-sidebar-primary text-sidebar-primary-foreground">
            <BrainIcon className="size-4" weight="duotone" />
          </div>
          <span>Zhermex</span>
        </Link>
      </div>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label="New chat"
        onClick={() => navigate({ to: "/" })}
      >
        <PlusIcon className="size-5" />
      </Button>
    </header>
  )
}
