import { createRootRoute, createRoute, createRouter, redirect } from "@tanstack/react-router"

import { AppShell } from "@/routes/layout/AppShell"
import { CronsPage } from "@/routes/pages/CronsPage"
import { MemoryPage } from "@/routes/pages/MemoryPage"
import { NewChatPage } from "@/routes/pages/NewChatPage"
import { SessionPage } from "@/routes/pages/SessionPage"
import { SettingsPage, isSettingsTab } from "@/routes/pages/SettingsPage"
import { SkillsPage } from "@/routes/pages/SkillsPage"
import { StatsPage } from "@/routes/pages/StatsPage"

const rootRoute = createRootRoute({
  component: AppShell,
})

const indexRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/",
  component: NewChatPage,
})

const sessionRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/sessions/$sessionId",
  component: SessionPage,
})

const memoryRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/memory",
  component: MemoryPage,
})

const skillsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/skills",
  component: SkillsPage,
})

const cronsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/crons",
  component: CronsPage,
})

const statsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/stats",
  component: StatsPage,
})

const settingsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/settings",
  beforeLoad: () => {
    throw redirect({
      to: "/settings/$tab",
      params: { tab: "profile" },
      replace: true,
    })
  },
})

const settingsTabRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/settings/$tab",
  beforeLoad: ({ params }) => {
    if (!isSettingsTab(params.tab)) {
      throw redirect({
        to: "/settings/$tab",
        params: { tab: "profile" },
        replace: true,
      })
    }
  },
  component: SettingsPage,
})

const routeTree = rootRoute.addChildren([
  indexRoute,
  sessionRoute,
  memoryRoute,
  skillsRoute,
  cronsRoute,
  statsRoute,
  settingsRoute,
  settingsTabRoute,
])

export const router = createRouter({ routeTree })

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router
  }
}
