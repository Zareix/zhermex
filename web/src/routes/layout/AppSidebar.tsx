import {
  BookOpenIcon,
  BrainIcon,
  ClockIcon,
  DesktopIcon,
  GearIcon,
  MoonIcon,
  PlusIcon,
  SignOutIcon,
  SunIcon,
} from "@phosphor-icons/react"
import { Link, useNavigate, useRouterState } from "@tanstack/react-router"

import { ProfileSwitcher } from "@/components/ProfileSwitcher"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarSeparator,
  useSidebar,
} from "@/components/ui/sidebar"
import { type ThemeMode, useTheme } from "@/lib/theme"

import { SidebarSessions } from "./SidebarSessions"

const configNavItems = [
  { to: "/memory" as const, label: "Memory & Soul", icon: BrainIcon },
  { to: "/skills" as const, label: "Skills", icon: BookOpenIcon },
  { to: "/crons" as const, label: "Crons", icon: ClockIcon },
  { to: "/settings" as const, label: "Settings", icon: GearIcon },
]

function ThemeIcon({ mode }: { mode: ThemeMode }) {
  if (mode === "light") return <SunIcon className="size-4" />
  if (mode === "dark") return <MoonIcon className="size-4" />
  return <DesktopIcon className="size-4" />
}

function themeLabel(mode: ThemeMode) {
  if (mode === "light") return "Theme: Light (click for Dark)"
  if (mode === "dark") return "Theme: Dark (click for System)"
  return "Theme: System (click for Light)"
}

export function AppSidebar({
  username,
  profileSlug,
  version,
  desktopVersion,
  onLogout,
}: {
  username: string
  profileSlug: string
  version?: string
  desktopVersion?: string
  onLogout: () => void
}) {
  const navigate = useNavigate()
  const pathname = useRouterState({ select: (s) => s.location.pathname })
  const { setOpenMobile } = useSidebar()
  const { mode, cycleMode } = useTheme()

  const closeMobile = () => setOpenMobile(false)

  return (
    <Sidebar>
      <SidebarHeader className="shrink-0 overflow-hidden border-b border-sidebar-border px-3 py-2.5">
        <div className="flex min-w-0 items-center justify-between gap-2">
          <Link
            to="/"
            onClick={closeMobile}
            className="flex min-w-0 items-center gap-2 font-semibold tracking-tight"
          >
            <div className="flex size-7 shrink-0 items-center justify-center rounded-md bg-sidebar-primary text-sidebar-primary-foreground">
              <BrainIcon className="size-4.5" weight="duotone" />
            </div>
            <span className="truncate">Zhermex</span>
          </Link>
          {version && (
            <Badge
              variant="outline"
              className="shrink-0 font-mono text-[10px]"
              title="Server version"
            >
              v{version}
            </Badge>
          )}
          {desktopVersion && (
            <Badge
              variant="outline"
              className="shrink-0 font-mono text-[10px]"
              title="Desktop version"
            >
              desktop v{desktopVersion}
            </Badge>
          )}
        </div>
      </SidebarHeader>

      <SidebarContent className="min-h-0 flex-1 overflow-hidden">
        {/* Chat & Scrollable Recent Sessions */}
        <SidebarGroup className="flex min-h-0 flex-1 flex-col overflow-hidden">
          <div className="mb-2 shrink-0 px-1">
            <Button
              variant="secondary"
              className="w-full justify-start gap-2"
              onClick={() => {
                closeMobile()
                navigate({ to: "/" })
              }}
            >
              <PlusIcon className="size-4" />
              <span>New chat</span>
            </Button>
          </div>
          <SidebarSessions onSelect={closeMobile} />
        </SidebarGroup>

        <SidebarSeparator className="mx-0 shrink-0" />

        {/* Configuration */}
        <SidebarGroup className="shrink-0 overflow-hidden">
          <SidebarGroupLabel>Configuration</SidebarGroupLabel>
          <SidebarGroupContent>
            <SidebarMenu className="min-w-0">
              {configNavItems.map(({ to, label, icon: Icon }) => (
                <SidebarMenuItem key={to} className="min-w-0">
                  <SidebarMenuButton
                    isActive={pathname === to || pathname.startsWith(`${to}/`)}
                    className="w-full min-w-0 overflow-hidden"
                    render={<Link to={to} onClick={closeMobile} />}
                  >
                    <Icon className="size-4 shrink-0" />
                    <span className="truncate">{label}</span>
                  </SidebarMenuButton>
                </SidebarMenuItem>
              ))}
            </SidebarMenu>
          </SidebarGroupContent>
        </SidebarGroup>
      </SidebarContent>

      <SidebarFooter className="shrink-0 overflow-hidden border-t border-sidebar-border p-2 pb-[max(0.5rem,env(safe-area-inset-bottom))]">
        <div className="flex items-center justify-between gap-1 text-xs">
          <ProfileSwitcher
            username={username}
            activeProfileSlug={profileSlug}
            onSwitched={closeMobile}
          />
          <div className="flex shrink-0 items-center gap-0.5">
            <Button
              variant="ghost"
              size="icon-sm"
              title={themeLabel(mode)}
              aria-label={themeLabel(mode)}
              onClick={cycleMode}
            >
              <ThemeIcon mode={mode} />
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              title="Sign out"
              aria-label="Sign out"
              onClick={onLogout}
            >
              <SignOutIcon className="size-4" />
            </Button>
          </div>
        </div>
      </SidebarFooter>
    </Sidebar>
  )
}
