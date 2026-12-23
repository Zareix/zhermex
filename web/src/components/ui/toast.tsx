import { Toast } from "@base-ui/react/toast"
import { ArrowSquareOutIcon, CheckIcon, WarningCircleIcon, XIcon } from "@phosphor-icons/react"
import { cn } from "cn"
import type * as React from "react"

export interface ToastAction {
  label: string
  href: string
}

interface ToastData {
  action?: ToastAction
}

export interface ToastOptions {
  description?: React.ReactNode
  action?: ToastAction
  timeout?: number
}

const toastManager = Toast.createToastManager<ToastData>()

function ToastList() {
  const { toasts } = Toast.useToastManager<ToastData>()
  return toasts.map((toast) => (
    <Toast.Root
      key={toast.id}
      toast={toast}
      role="status"
      aria-live="polite"
      className={cn(
        "pointer-events-auto relative w-full text-sm transition-[opacity,transform] duration-200 ease-out outline-none",
        "data-ending-style:translate-y-2 data-ending-style:opacity-0 data-starting-style:translate-y-2 data-starting-style:opacity-0",
        "data-limited:hidden",
      )}
    >
      <Toast.Content className="flex items-start gap-2.5 rounded-lg border border-border bg-card p-3 text-card-foreground shadow-lg">
        {toast.type === "error" ? (
          <WarningCircleIcon className="mt-0.5 size-4 shrink-0 text-destructive" weight="fill" />
        ) : (
          <CheckIcon className="mt-0.5 size-4 shrink-0 text-emerald-600 dark:text-emerald-400" />
        )}
        <div className="min-w-0 flex-1 space-y-1">
          {toast.title && (
            <Toast.Title className="text-sm font-medium break-words">{toast.title}</Toast.Title>
          )}
          {toast.description && (
            <Toast.Description className="text-xs break-words text-muted-foreground">
              {toast.description}
            </Toast.Description>
          )}
          {toast.data?.action && (
            <a
              href={toast.data.action.href}
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-1 text-xs font-medium text-primary hover:underline"
            >
              <span>{toast.data.action.label}</span>
              <ArrowSquareOutIcon className="size-3.5" />
            </a>
          )}
        </div>
        <Toast.Close
          aria-label="Dismiss notification"
          className="flex size-6 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
        >
          <XIcon className="size-3.5" />
        </Toast.Close>
      </Toast.Content>
    </Toast.Root>
  ))
}

export function ToastProvider({ children }: { children: React.ReactNode }) {
  return (
    <Toast.Provider toastManager={toastManager} timeout={4000} limit={4}>
      {children}
      <Toast.Portal>
        <Toast.Viewport
          role="status"
          aria-live="polite"
          aria-label="Notifications"
          className="pointer-events-none fixed right-4 bottom-[max(1rem,env(safe-area-inset-bottom))] left-4 z-[100] flex flex-col gap-2 sm:left-auto sm:w-[22.5rem]"
        >
          <ToastList />
        </Toast.Viewport>
      </Toast.Portal>
    </Toast.Provider>
  )
}

export function useToast() {
  const manager = Toast.useToastManager<ToastData>()
  const show = (type: "success" | "error", title: string, options?: ToastOptions) => {
    manager.add({
      title,
      description: options?.description,
      type,
      timeout: options?.timeout ?? 4000,
      priority: type === "error" ? "high" : "low",
      data: { action: options?.action },
    })
  }
  return {
    success: (title: string, options?: ToastOptions) => show("success", title, options),
    error: (title: string, options?: ToastOptions) => show("error", title, options),
  }
}
