import {
  BookOpenIcon,
  BrainIcon,
  ChartBarIcon,
  ChatCircleTextIcon,
  ClockIcon,
  DesktopIcon,
  GearIcon,
  GitBranchIcon,
  MoonIcon,
  SignOutIcon,
  SunIcon,
} from "@phosphor-icons/react"
import { Link, useNavigate, useRouterState } from "@tanstack/react-router"

import { ProfileSwitcher } from "@/components/ProfileSwitcher"
import { Button } from "@/components/ui/button"
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  useSidebar,
} from "@/components/ui/sidebar"
import { isDesktopApp } from "@/lib/desktop"
import { type ThemeMode, useTheme } from "@/lib/theme"
import { isCodeAvailable, useAuthStatus } from "@/lib/useProfiles"

import { SidebarSessions } from "./SidebarSessions"

const configNavItems = [
  { to: "/memory" as const, label: "Memory & Soul", icon: BrainIcon },
  { to: "/skills" as const, label: "Skills", icon: BookOpenIcon },
  { to: "/crons" as const, label: "Crons", icon: ClockIcon },
  { to: "/stats" as const, label: "Usage & Health", icon: ChartBarIcon },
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
  onLogout,
}: {
  username: string
  profileSlug: string
  onLogout: () => void
}) {
  const navigate = useNavigate()
  const pathname = useRouterState({ select: (s) => s.location.pathname })
  const { setOpenMobile } = useSidebar()
  const { mode, cycleMode } = useTheme()
  const authQuery = useAuthStatus()
  const codeAvailable = isCodeAvailable(authQuery.data)

  const navItems = codeAvailable
    ? [
        ...configNavItems.slice(0, 3),
        { to: "/code" as const, label: "Code", icon: GitBranchIcon },
        ...configNavItems.slice(3),
      ]
    : configNavItems

  const closeMobile = () => setOpenMobile(false)

  return (
    <Sidebar>
      <SidebarHeader className="shrink-0 overflow-hidden px-3 py-2.5">
        {/* macOS hiddenInset: keep the logo clear of the traffic lights. */}
        {isDesktopApp() && <div aria-hidden className="h-7" />}
        <div className="flex min-w-0 items-center justify-between gap-2">
          <Link
            to="/"
            onClick={closeMobile}
            className="truncate font-display text-lg font-semibold tracking-wide"
          >
            Zhermex
          </Link>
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
              <ChatCircleTextIcon className="size-4" />
              <span>New chat</span>
            </Button>
          </div>
          <SidebarSessions onSelect={closeMobile} />
        </SidebarGroup>

        {/* Configuration */}
        <SidebarGroup className="shrink-0 overflow-hidden">
          <SidebarGroupContent>
            <SidebarMenu className="min-w-0 flex-row justify-around">
              {navItems.map(({ to, label, icon: Icon }) => (
                <SidebarMenuItem key={to} className="min-w-0">
                  <SidebarMenuButton
                    isActive={pathname === to || pathname.startsWith(`${to}/`)}
                    title={label}
                    aria-label={label}
                    className="w-full min-w-0 overflow-hidden"
                    render={<Link to={to} onClick={closeMobile} />}
                  >
                    <Icon className="size-4 shrink-0" />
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
