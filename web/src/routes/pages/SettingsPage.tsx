import {
  BellIcon,
  CheckIcon,
  CodeIcon,
  GlobeIcon,
  KeyIcon,
  LockKeyIcon,
  PlugsConnectedIcon,
  SlidersHorizontalIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate, useParams } from "@tanstack/react-router"
import { useState } from "react"

import { McpSettingsTab } from "@/components/McpSettingsTab"
import { GlobalSettingsForm } from "@/components/settings/GlobalSettingsForm"
import { ProfileSettingsForm } from "@/components/settings/ProfileSettingsForm"
import { SecretsSettingsTab } from "@/components/settings/SecretsSettingsTab"
import { TokensSettingsTab } from "@/components/settings/TokensSettingsTab"
import { YamlSettingsTab } from "@/components/settings/YamlSettingsTab"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { Skeleton } from "@/components/ui/skeleton"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { WebSettingsTab } from "@/components/WebSettingsTab"
import { ApiClientError, api } from "@/lib/api"
import { isSettingsTab } from "@/lib/settings-tabs"

export function SettingsPage() {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const { tab } = useParams({ strict: false }) as { tab?: string }
  const activeTab = isSettingsTab(tab ?? "") ? tab : "profile"
  const [statusMsg, setStatusMsg] = useState<string | null>(null)
  const [errorMsg, setErrorMsg] = useState<string | null>(null)

  const configQuery = useQuery({
    queryKey: ["config"],
    queryFn: api.getConfig,
  })

  const flashSuccess = (msg: string) => {
    setErrorMsg(null)
    setStatusMsg(msg)
    setTimeout(() => setStatusMsg(null), 3500)
  }

  const saveConfigMutation = useMutation({
    mutationFn: api.putConfig,
    onSuccess: (updated, vars) => {
      queryClient.setQueryData(["config"], updated)
      if (vars.scope === "global") {
        queryClient.invalidateQueries({ queryKey: ["provider-models"] })
      }
      flashSuccess(
        `Saved ${vars.scope === "global" ? "config.yaml" : "profile.yaml"} (validated & backed up).`,
      )
    },
    onError: (err) => {
      setStatusMsg(null)
      setErrorMsg(err instanceof ApiClientError ? err.message : "Failed to save config")
    },
  })

  const testNotifyMutation = useMutation({
    mutationFn: (notifier?: string) => api.testNotify({ notifier }),
    onSuccess: (res) => {
      flashSuccess(`Test notification sent via '${res.notifier}'.`)
    },
    onError: (err) => {
      setStatusMsg(null)
      setErrorMsg(err instanceof ApiClientError ? err.message : "Notification failed")
    },
  })

  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-4 pb-[max(1rem,env(safe-area-inset-bottom))] md:p-6">
      <div className="mx-auto max-w-4xl space-y-4">
        <div>
          <h1 className="text-lg font-semibold tracking-tight md:text-xl">Settings</h1>
          <p className="text-xs text-muted-foreground">
            Structured configuration forms backed by validated YAML files (with automatic backups),
            Bark/webhook notifications, and Bearer API tokens.
          </p>
        </div>

        {errorMsg && (
          <Alert variant="destructive">
            <WarningCircleIcon className="size-4" />
            <AlertDescription>{errorMsg}</AlertDescription>
          </Alert>
        )}
        {statusMsg && (
          <Alert>
            <CheckIcon className="size-4" />
            <AlertDescription>{statusMsg}</AlertDescription>
          </Alert>
        )}

        <Tabs
          value={activeTab}
          onValueChange={(next) => {
            if (typeof next === "string" && isSettingsTab(next) && next !== activeTab) {
              navigate({ to: "/settings/$tab", params: { tab: next } })
            }
          }}
        >
          <TabsList className="grid h-auto! w-full grid-cols-2 sm:grid-cols-3 lg:inline-flex lg:h-8! lg:w-auto">
            <TabsTrigger value="profile">
              <SlidersHorizontalIcon className="size-3.5" />
              <span>Agent & Profile</span>
            </TabsTrigger>
            <TabsTrigger value="web">
              <GlobeIcon className="size-3.5" />
              <span>Web</span>
            </TabsTrigger>
            <TabsTrigger value="mcp">
              <PlugsConnectedIcon className="size-3.5" />
              <span>MCP</span>
            </TabsTrigger>
            <TabsTrigger value="secrets">
              <LockKeyIcon className="size-3.5" />
              <span>Secrets</span>
            </TabsTrigger>
            <TabsTrigger value="global">
              <BellIcon className="size-3.5" />
              <span>Providers & Notifiers</span>
            </TabsTrigger>
            <TabsTrigger value="tokens">
              <KeyIcon className="size-3.5" />
              <span>API Tokens</span>
            </TabsTrigger>
            <TabsTrigger value="yaml">
              <CodeIcon className="size-3.5" />
              <span>Raw YAML</span>
            </TabsTrigger>
          </TabsList>

          <TabsContent keepMounted value="profile" className="mt-4">
            {configQuery.isLoading || !configQuery.data ? (
              <Skeleton className="h-96 w-full rounded-xl" />
            ) : (
              <ProfileSettingsForm
                key={configQuery.data.profile_yaml}
                data={configQuery.data}
                isSaving={saveConfigMutation.isPending}
                onSave={async (profile) => {
                  await saveConfigMutation.mutateAsync({ scope: "profile", profile })
                }}
              />
            )}
          </TabsContent>

          <TabsContent keepMounted value="web" className="mt-4">
            {configQuery.isLoading || !configQuery.data ? (
              <Skeleton className="h-96 w-full rounded-xl" />
            ) : (
              <WebSettingsTab
                key={configQuery.data.profile_yaml}
                data={configQuery.data}
                isSaving={saveConfigMutation.isPending}
                onSave={async (profile) => {
                  await saveConfigMutation.mutateAsync({ scope: "profile", profile })
                }}
              />
            )}
          </TabsContent>

          <TabsContent keepMounted value="mcp" className="mt-4">
            {configQuery.isLoading || !configQuery.data ? (
              <Skeleton className="h-96 w-full rounded-xl" />
            ) : (
              <McpSettingsTab
                key={configQuery.data.profile_yaml}
                data={configQuery.data}
                isSaving={saveConfigMutation.isPending}
                onSaveProfile={async (profile) => {
                  await saveConfigMutation.mutateAsync({ scope: "profile", profile })
                }}
                onFlash={flashSuccess}
                onError={(msg) => {
                  setStatusMsg(null)
                  setErrorMsg(msg)
                }}
              />
            )}
          </TabsContent>

          <TabsContent keepMounted value="secrets" className="mt-4">
            {configQuery.isLoading || !configQuery.data ? (
              <Skeleton className="h-96 w-full rounded-xl" />
            ) : (
              <SecretsSettingsTab
                key={configQuery.data.profile_yaml}
                data={configQuery.data}
                isSaving={saveConfigMutation.isPending}
                onSaveProfile={async (profile) => {
                  await saveConfigMutation.mutateAsync({ scope: "profile", profile })
                }}
                onFlash={flashSuccess}
                onError={(msg) => {
                  setStatusMsg(null)
                  setErrorMsg(msg)
                }}
              />
            )}
          </TabsContent>

          <TabsContent keepMounted value="global" className="mt-4">
            {configQuery.isLoading || !configQuery.data ? (
              <Skeleton className="h-96 w-full rounded-xl" />
            ) : (
              <GlobalSettingsForm
                key={configQuery.data.global_yaml}
                data={configQuery.data}
                isSaving={saveConfigMutation.isPending}
                isTestingNotify={testNotifyMutation.isPending}
                onTestNotify={(name) => testNotifyMutation.mutate(name)}
                onSave={async (global) => {
                  await saveConfigMutation.mutateAsync({ scope: "global", global })
                }}
              />
            )}
          </TabsContent>

          <TabsContent keepMounted value="tokens" className="mt-4">
            <TokensSettingsTab onError={setErrorMsg} />
          </TabsContent>

          <TabsContent keepMounted value="yaml" className="mt-4">
            <YamlSettingsTab
              isSaving={saveConfigMutation.isPending}
              onSave={(scope, yaml) => saveConfigMutation.mutate({ scope, yaml })}
            />
          </TabsContent>
        </Tabs>
      </div>
    </div>
  )
}
