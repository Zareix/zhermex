import { createRootRoute, createRoute, createRouter, redirect } from "@tanstack/react-router"
import { Suspense, lazy } from "react"
import type { ComponentType } from "react"

import { Skeleton } from "@/components/ui/skeleton"
import { getActiveProfileSlug, setActiveProfileSlug } from "@/lib/api"
import { resolveSettingsTab } from "@/lib/settings-tabs"
import { AppShell } from "@/routes/layout/AppShell"
import { NewChatPage } from "@/routes/pages/NewChatPage"
import { SessionPage } from "@/routes/pages/SessionPage"

// Secondary pages are code-split: their forms, tables and charts stay out of
// the chat bundle until the route is visited.
const CronsPage = lazy(() =>
  import("@/routes/pages/CronsPage").then((mod) => ({ default: mod.CronsPage })),
)
const CodePage = lazy(() =>
  import("@/routes/pages/CodePage").then((mod) => ({ default: mod.CodePage })),
)
const MemoryPage = lazy(() =>
  import("@/routes/pages/MemoryPage").then((mod) => ({ default: mod.MemoryPage })),
)
const SettingsPage = lazy(() =>
  import("@/routes/pages/SettingsPage").then((mod) => ({ default: mod.SettingsPage })),
)
const SkillsPage = lazy(() =>
  import("@/routes/pages/SkillsPage").then((mod) => ({ default: mod.SkillsPage })),
)
const StatsPage = lazy(() =>
  import("@/routes/pages/StatsPage").then((mod) => ({ default: mod.StatsPage })),
)

function withSuspense(Page: ComponentType) {
  return function LazyPage() {
    return (
      <Suspense
        fallback={
          <div className="mx-auto w-full max-w-3xl p-4 md:p-6">
            <Skeleton className="h-32 w-full rounded-xl" />
          </div>
        }
      >
        <Page />
      </Suspense>
    )
  }
}

const PROFILE_SLUG_RE = /^[a-zA-Z0-9_-]{1,64}$/

const rootRoute = createRootRoute({
  beforeLoad: ({ location }) => {
    const requested = new URLSearchParams(location.searchStr).get("profile")?.trim()
    if (requested && PROFILE_SLUG_RE.test(requested) && requested !== getActiveProfileSlug()) {
      setActiveProfileSlug(requested)
    }
  },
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
  component: withSuspense(MemoryPage),
})

const skillsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/skills",
  component: withSuspense(SkillsPage),
})

const cronsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/crons",
  component: withSuspense(CronsPage),
})

const codeRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/code",
  component: withSuspense(CodePage),
})

const statsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/stats",
  component: withSuspense(StatsPage),
})

const settingsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/settings",
  beforeLoad: () => {
    throw redirect({
      to: "/settings/$tab",
      params: { tab: "providers" },
      replace: true,
    })
  },
})

const settingsTabRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/settings/$tab",
  beforeLoad: ({ params }) => {
    const resolved = resolveSettingsTab(params.tab)
    if (!resolved) {
      throw redirect({
        to: "/settings/$tab",
        params: { tab: "providers" },
        replace: true,
      })
    }
    if (resolved !== params.tab) {
      throw redirect({
        to: "/settings/$tab",
        params: { tab: resolved },
        replace: true,
      })
    }
  },
  component: withSuspense(SettingsPage),
})

const routeTree = rootRoute.addChildren([
  indexRoute,
  sessionRoute,
  memoryRoute,
  skillsRoute,
  cronsRoute,
  codeRoute,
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
