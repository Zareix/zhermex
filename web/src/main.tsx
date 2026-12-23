import { createAsyncStoragePersister } from "@tanstack/query-async-storage-persister"
import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { PersistQueryClientProvider } from "@tanstack/react-query-persist-client"
import { RouterProvider } from "@tanstack/react-router"
import { StrictMode } from "react"
import { createRoot } from "react-dom/client"

import { OfflineBanner } from "@/components/OfflineBanner"
import { TooltipProvider } from "@/components/ui/tooltip"

import "./index.css"
import { router } from "@/routes/router"

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 10_000,
      refetchOnWindowFocus: false,
    },
  },
})

// Persisted query cache: powers the desktop offline mode (read-only cached data).
const persister = createAsyncStoragePersister({
  storage: window.localStorage,
  key: "zhermex:query-cache",
})

// Full session logs / editors would blow the 5 MB localStorage quota; lists and config stay.
const NON_PERSISTED_QUERIES = new Set([
  "session",
  "skill",
  "memory",
  "session-queue",
  "revision-diff",
])

const rootEl = document.getElementById("root")
if (!rootEl) {
  throw new Error("Root element not found")
}

createRoot(rootEl).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <PersistQueryClientProvider
        client={queryClient}
        persistOptions={{
          persister,
          buster: "v2",
          maxAge: 1000 * 60 * 60 * 24 * 7,
          dehydrateOptions: {
            shouldDehydrateQuery: (query) =>
              query.state.status === "success" &&
              !NON_PERSISTED_QUERIES.has(String(query.queryKey[0])),
          },
        }}
      >
        <OfflineBanner />
        <TooltipProvider>
          <RouterProvider router={router} />
        </TooltipProvider>
      </PersistQueryClientProvider>
    </QueryClientProvider>
  </StrictMode>,
)
