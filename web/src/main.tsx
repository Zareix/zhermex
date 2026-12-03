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

const rootEl = document.getElementById("root")
if (!rootEl) {
  throw new Error("Root element not found")
}

createRoot(rootEl).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <PersistQueryClientProvider
        client={queryClient}
        persistOptions={{ persister, buster: "v1", maxAge: 1000 * 60 * 60 * 24 * 7 }}
      >
        <OfflineBanner />
        <TooltipProvider>
          <RouterProvider router={router} />
        </TooltipProvider>
      </PersistQueryClientProvider>
    </QueryClientProvider>
  </StrictMode>,
)
