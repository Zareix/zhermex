import {
  BellIcon,
  CaretRightIcon,
  CheckIcon,
  CodeIcon,
  CpuIcon,
  DatabaseIcon,
  GitBranchIcon,
  GlobeIcon,
  KeyIcon,
  LockKeyIcon,
  PlugsConnectedIcon,
  PlugsIcon,
  PulseIcon,
  SlidersHorizontalIcon,
  UserCircleIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate, useParams } from "@tanstack/react-router"
import type { ComponentType } from "react"
import { useRef, useState } from "react"

import { McpSettingsTab } from "@/components/McpSettingsTab"
import { ProfileBotAvatar } from "@/components/ProfileBotAvatar"
import { CodeSettingsSection } from "@/components/settings/CodeSettingsSection"
import { IntegrationsSettingsSection } from "@/components/settings/IntegrationsSettingsSection"
import { NotifiersSettingsSection } from "@/components/settings/NotifiersSettingsSection"
import { ObservabilitySettingsSection } from "@/components/settings/ObservabilitySettingsSection"
import { ProfileSettingsForm } from "@/components/settings/ProfileSettingsForm"
import { ProvidersSettingsSection } from "@/components/settings/ProvidersSettingsSection"
import { SecretsSettingsTab } from "@/components/settings/SecretsSettingsTab"
import { ServerStorageSettingsSection } from "@/components/settings/ServerStorageSettingsSection"
import { TokensSettingsTab } from "@/components/settings/TokensSettingsTab"
import { YamlSettingsTab } from "@/components/settings/YamlSettingsTab"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible"
import { Separator } from "@/components/ui/separator"
import { Skeleton } from "@/components/ui/skeleton"
import { WebSettingsTab } from "@/components/WebSettingsTab"
import { ApiClientError, type ProfileRecord, api } from "@/lib/api"
import {
  GLOBAL_SETTINGS_TABS,
  PROFILE_SETTINGS_TABS,
  SETTINGS_TAB_META,
  type SettingsScope,
  type SettingsTab,
  resolveSettingsTab,
} from "@/lib/settings-tabs"
import { useAuthStatus, useProfiles } from "@/lib/useProfiles"
import { cn } from "@/lib/utils"

const TAB_ICONS: Record<SettingsTab, ComponentType<{ className?: string }>> = {
  profile: SlidersHorizontalIcon,
  web: GlobeIcon,
  mcp: PlugsConnectedIcon,
  secrets: LockKeyIcon,
  code: GitBranchIcon,
  "profile-yaml": CodeIcon,
  providers: CpuIcon,
  notifiers: BellIcon,
  integrations: PlugsIcon,
  server: DatabaseIcon,
  observability: PulseIcon,
  tokens: KeyIcon,
  "global-yaml": CodeIcon,
}

export function SettingsPage() {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const { tab } = useParams({ strict: false }) as { tab?: string }
  const activeTab: SettingsTab = resolveSettingsTab(tab ?? "") ?? "providers"
  const activeMeta = SETTINGS_TAB_META[activeTab]
  const activeScope: SettingsScope = activeMeta.scope

  const authQuery = useAuthStatus()
  const profilesQuery = useProfiles()
  const authActiveProfile = authQuery.data?.active_profile ?? undefined
  const profiles: ProfileRecord[] =
    profilesQuery.data && profilesQuery.data.length > 0
      ? profilesQuery.data
      : authActiveProfile
        ? [authActiveProfile]
        : []
  const activeProfile =
    profiles.find((p) => p.slug === authActiveProfile?.slug) ?? authActiveProfile

  const [selectedProfileSlug, setSelectedProfileSlug] = useState<string | null>(null)
  const targetProfileSlug = selectedProfileSlug ?? activeProfile?.slug ?? profiles.at(0)?.slug
  const targetProfile =
    profiles.find((p) => p.slug === targetProfileSlug) ?? activeProfile ?? profiles.at(0)

  // Profiles start collapsed in the accordion when landing on Global; if opened
  // directly on a profile section URL, expand that profile automatically.
  const [openAccordionSlug, setOpenAccordionSlug] = useState<string | null>(() =>
    activeScope === "profile" ? (targetProfileSlug ?? null) : null,
  )

  const lastTabByScope = useRef<Record<SettingsScope, SettingsTab>>({
    global: "providers",
    profile: "profile",
  })
  lastTabByScope.current[activeScope] = activeTab

  const [statusMsg, setStatusMsg] = useState<string | null>(null)
  const [errorMsg, setErrorMsg] = useState<string | null>(null)

  const configQueryKey = ["config", targetProfileSlug ?? "__active__"] as const
  const configQuery = useQuery({
    queryKey: configQueryKey,
    queryFn: () => api.getConfigForProfile(targetProfileSlug),
  })

  const flashSuccess = (msg: string) => {
    setErrorMsg(null)
    setStatusMsg(msg)
    setTimeout(() => setStatusMsg(null), 3500)
  }

  const saveConfigMutation = useMutation({
    mutationFn: (vars: {
      scope: "profile" | "global"
      yaml?: string
      profile?: Parameters<typeof api.putConfig>[0]["profile"]
      global?: Parameters<typeof api.putConfig>[0]["global"]
      profileSlug?: string
    }) => {
      const { profileSlug, ...body } = vars
      return api.putConfig(body, profileSlug)
    },
    onSuccess: (updated, vars) => {
      queryClient.invalidateQueries({ queryKey: ["auth-status"] })
      if (vars.scope === "global") {
        queryClient.setQueryData(configQueryKey, updated)
        queryClient.invalidateQueries({ queryKey: ["config"] })
        queryClient.invalidateQueries({ queryKey: ["provider-models"] })
        flashSuccess("Saved config.yaml (validated & backed up).")
      } else {
        const slugKey = vars.profileSlug ?? targetProfileSlug ?? "__active__"
        queryClient.setQueryData(["config", slugKey], updated)
        if (!vars.profileSlug || vars.profileSlug === activeProfile?.slug) {
          queryClient.invalidateQueries({ queryKey: ["config"] })
        }
        flashSuccess(
          `Saved ${vars.profileSlug ? `${vars.profileSlug}/` : ""}profile.yaml (validated & backed up).`,
        )
      }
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

  const goToTab = (next: SettingsTab) => {
    setErrorMsg(null)
    if (next !== activeTab) {
      navigate({ to: "/settings/$tab", params: { tab: next } })
    }
  }

  const selectProfileTab = (profileSlug: string, nextTab: SettingsTab) => {
    setSelectedProfileSlug(profileSlug)
    setOpenAccordionSlug(profileSlug)
    goToTab(nextTab)
  }

  const switchScope = (scope: SettingsScope) => {
    if (scope === activeScope) return
    if (scope === "profile" && targetProfileSlug) {
      setOpenAccordionSlug(targetProfileSlug)
    }
    goToTab(lastTabByScope.current[scope])
  }

  const targetDisplayName =
    targetProfile?.display_name || targetProfile?.slug || targetProfileSlug || "Profile"
  const mobileScopeTabs = activeScope === "global" ? GLOBAL_SETTINGS_TABS : PROFILE_SETTINGS_TABS

  const renderGlobalNavButton = (id: SettingsTab) => {
    const meta = SETTINGS_TAB_META[id]
    const Icon = TAB_ICONS[id]
    const isActive = id === activeTab
    return (
      <button
        key={id}
        type="button"
        aria-current={isActive ? "page" : undefined}
        onClick={() => goToTab(id)}
        className={cn(
          "flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left text-sm transition-colors",
          isActive
            ? "bg-accent font-medium text-accent-foreground"
            : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
        )}
      >
        <Icon className={cn("size-4 shrink-0", isActive ? "text-foreground" : "opacity-75")} />
        <span className="truncate">{meta.label}</span>
      </button>
    )
  }

  const renderProfileNavButton = (profileSlug: string, id: SettingsTab) => {
    const meta = SETTINGS_TAB_META[id]
    const Icon = TAB_ICONS[id]
    const isActive = id === activeTab && targetProfileSlug === profileSlug
    return (
      <button
        key={`${profileSlug}:${id}`}
        type="button"
        aria-current={isActive ? "page" : undefined}
        onClick={() => selectProfileTab(profileSlug, id)}
        className={cn(
          "flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-[13px] transition-colors",
          isActive
            ? "bg-accent font-medium text-accent-foreground"
            : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
        )}
      >
        <Icon className={cn("size-3.5 shrink-0", isActive ? "text-foreground" : "opacity-75")} />
        <span className="truncate">{meta.label}</span>
      </button>
    )
  }

  const renderSectionContent = () => {
    if (activeTab === "tokens") {
      return <TokensSettingsTab onError={setErrorMsg} />
    }

    if (configQuery.isLoading || !configQuery.data) {
      return <Skeleton className="h-96 w-full rounded-xl" />
    }

    const data = configQuery.data
    const profileKey = `${targetProfileSlug ?? "__active__"}:${data.profile_yaml}`

    switch (activeTab) {
      case "providers":
        return (
          <ProvidersSettingsSection
            key={data.global_yaml}
            data={data}
            isSaving={saveConfigMutation.isPending}
            onSave={async (global) => {
              await saveConfigMutation.mutateAsync({ scope: "global", global })
            }}
          />
        )
      case "notifiers":
        return (
          <NotifiersSettingsSection
            key={data.global_yaml}
            data={data}
            isSaving={saveConfigMutation.isPending}
            isTestingNotify={testNotifyMutation.isPending}
            onTestNotify={(name) => testNotifyMutation.mutate(name)}
            onSave={async (global) => {
              await saveConfigMutation.mutateAsync({ scope: "global", global })
            }}
          />
        )
      case "integrations":
        return (
          <IntegrationsSettingsSection
            key={data.global_yaml}
            data={data}
            isSaving={saveConfigMutation.isPending}
            onSave={async (global) => {
              await saveConfigMutation.mutateAsync({ scope: "global", global })
            }}
          />
        )
      case "server":
        return (
          <ServerStorageSettingsSection
            key={data.global_yaml}
            data={data}
            isSaving={saveConfigMutation.isPending}
            onSave={async (global) => {
              await saveConfigMutation.mutateAsync({ scope: "global", global })
            }}
          />
        )
      case "observability":
        return (
          <ObservabilitySettingsSection
            key={data.global_yaml}
            data={data}
            isSaving={saveConfigMutation.isPending}
            onSave={async (global) => {
              await saveConfigMutation.mutateAsync({ scope: "global", global })
            }}
          />
        )
      case "global-yaml":
        return (
          <YamlSettingsTab
            key={data.global_yaml}
            scope="global"
            initialYaml={data.global_yaml}
            isSaving={saveConfigMutation.isPending}
            onSave={(scope, yaml) => saveConfigMutation.mutate({ scope, yaml })}
          />
        )
      case "profile":
        return (
          <ProfileSettingsForm
            key={profileKey}
            data={data}
            isSaving={saveConfigMutation.isPending}
            onSave={async (profile) => {
              await saveConfigMutation.mutateAsync({
                scope: "profile",
                profile,
                profileSlug: targetProfileSlug,
              })
            }}
          />
        )
      case "web":
        return (
          <WebSettingsTab
            key={profileKey}
            data={data}
            isSaving={saveConfigMutation.isPending}
            onSave={async (profile) => {
              await saveConfigMutation.mutateAsync({
                scope: "profile",
                profile,
                profileSlug: targetProfileSlug,
              })
            }}
          />
        )
      case "mcp":
        return (
          <McpSettingsTab
            key={profileKey}
            data={data}
            profileSlug={targetProfileSlug}
            isSaving={saveConfigMutation.isPending}
            onSaveProfile={async (profile) => {
              await saveConfigMutation.mutateAsync({
                scope: "profile",
                profile,
                profileSlug: targetProfileSlug,
              })
            }}
            onFlash={flashSuccess}
            onError={(msg) => {
              setStatusMsg(null)
              setErrorMsg(msg)
            }}
          />
        )
      case "secrets":
        return (
          <SecretsSettingsTab
            key={profileKey}
            data={data}
            profileSlug={targetProfileSlug}
            isSaving={saveConfigMutation.isPending}
            onSaveProfile={async (profile) => {
              await saveConfigMutation.mutateAsync({
                scope: "profile",
                profile,
                profileSlug: targetProfileSlug,
              })
            }}
            onFlash={flashSuccess}
            onError={(msg) => {
              setStatusMsg(null)
              setErrorMsg(msg)
            }}
          />
        )
      case "code":
        return (
          <CodeSettingsSection
            key={profileKey}
            data={data}
            isSaving={saveConfigMutation.isPending}
            onSave={async (profile) => {
              await saveConfigMutation.mutateAsync({
                scope: "profile",
                profile,
                profileSlug: targetProfileSlug,
              })
            }}
          />
        )
      case "profile-yaml":
        return (
          <YamlSettingsTab
            key={profileKey}
            scope="profile"
            initialYaml={data.profile_yaml}
            isSaving={saveConfigMutation.isPending}
            onSave={(scope, yaml) =>
              saveConfigMutation.mutate({ scope, yaml, profileSlug: targetProfileSlug })
            }
          />
        )
    }
  }

  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-4 py-5 pb-[max(1.5rem,env(safe-area-inset-bottom))] md:px-6 md:py-6">
      <div className="mx-auto max-w-5xl space-y-5">
        {/* Page Header */}
        <div className="space-y-1">
          <h1 className="text-lg font-semibold tracking-tight md:text-xl">Settings</h1>
          <p className="text-xs text-muted-foreground">
            Global settings apply across the entire Zhermex instance; profile settings override a
            single profile.
          </p>
        </div>

        {/* Mobile Scope Switcher (Global first) + Profile Picker + Section Pills */}
        <div className="space-y-2.5 md:hidden">
          <div
            role="tablist"
            aria-label="Configuration scope"
            className="grid grid-cols-2 gap-1 rounded-lg bg-muted p-1"
          >
            <button
              type="button"
              role="tab"
              aria-selected={activeScope === "global"}
              onClick={() => switchScope("global")}
              className={cn(
                "flex min-w-0 items-center justify-center gap-1.5 rounded-md px-2.5 py-1.5 text-xs font-medium transition-all",
                activeScope === "global"
                  ? "bg-background text-foreground shadow-xs"
                  : "text-muted-foreground hover:text-foreground",
              )}
            >
              <GlobeIcon className="size-4 shrink-0" />
              <span>Global</span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={activeScope === "profile"}
              onClick={() => switchScope("profile")}
              className={cn(
                "flex min-w-0 items-center justify-center gap-1.5 rounded-md px-2.5 py-1.5 text-xs font-medium transition-all",
                activeScope === "profile"
                  ? "bg-background text-foreground shadow-xs"
                  : "text-muted-foreground hover:text-foreground",
              )}
            >
              {targetProfile ? (
                <ProfileBotAvatar profile={targetProfile} size={16} paused />
              ) : (
                <UserCircleIcon className="size-4 shrink-0" />
              )}
              <span className="truncate">
                {profiles.length > 1 ? `Profiles (${profiles.length})` : targetDisplayName}
              </span>
            </button>
          </div>

          {activeScope === "profile" && profiles.length > 1 && (
            <div
              role="radiogroup"
              aria-label="Select profile"
              className="-mx-4 flex gap-1.5 overflow-x-auto px-4 pb-0.5"
            >
              {profiles.map((p) => {
                const isSelected = p.slug === targetProfileSlug
                return (
                  <button
                    key={p.slug}
                    type="button"
                    role="radio"
                    aria-checked={isSelected}
                    onClick={() => {
                      setSelectedProfileSlug(p.slug)
                      setOpenAccordionSlug(p.slug)
                    }}
                    className={cn(
                      "inline-flex shrink-0 items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs font-medium whitespace-nowrap transition-colors",
                      isSelected
                        ? "border-primary/40 bg-primary/10 text-primary"
                        : "border-border bg-card text-muted-foreground hover:text-foreground",
                    )}
                  >
                    <ProfileBotAvatar profile={p} size={14} paused />
                    <span>{p.display_name}</span>
                  </button>
                )
              })}
            </div>
          )}

          <nav
            aria-label={activeScope === "global" ? "Global sections" : "Profile sections"}
            className="-mx-4 flex gap-1.5 overflow-x-auto px-4 pb-0.5"
          >
            {mobileScopeTabs.map((id) => {
              const meta = SETTINGS_TAB_META[id]
              const Icon = TAB_ICONS[id]
              const isActive = id === activeTab
              return (
                <button
                  key={id}
                  type="button"
                  aria-current={isActive ? "page" : undefined}
                  onClick={() => goToTab(id)}
                  className={cn(
                    "inline-flex shrink-0 items-center gap-1.5 rounded-md border px-2.5 py-1.5 text-xs font-medium whitespace-nowrap transition-colors",
                    isActive
                      ? "border-primary/40 bg-primary/10 text-primary"
                      : "border-border bg-card text-muted-foreground hover:text-foreground",
                  )}
                >
                  <Icon className="size-3.5 shrink-0" />
                  <span>{meta.shortLabel}</span>
                </button>
              )
            })}
          </nav>
        </div>

        {/* Desktop 2-column layout (Sidebar Nav + Content) */}
        <div className="md:grid md:grid-cols-[232px_minmax(0,1fr)] md:items-start md:gap-8">
          <aside className="hidden space-y-4 md:sticky md:top-0 md:block">
            {/* Global Group (First) */}
            <div className="space-y-1.5">
              <div className="rounded-lg border border-border bg-muted/40 px-2.5 py-2">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[10px] font-semibold tracking-wider text-muted-foreground uppercase">
                    Global
                  </span>
                  <span className="font-mono text-[10px] text-muted-foreground">config.yaml</span>
                </div>
                <div className="mt-1 flex items-center gap-2">
                  <GlobeIcon className="size-4 shrink-0 text-muted-foreground" />
                  <p className="truncate text-xs font-medium text-foreground">All profiles</p>
                </div>
              </div>
              <nav aria-label="Global settings" className="space-y-0.5">
                {GLOBAL_SETTINGS_TABS.map(renderGlobalNavButton)}
              </nav>
            </div>

            <Separator />

            {/* Profiles Accordion (All profiles below, collapsed by default) */}
            <div className="space-y-2">
              <div className="flex items-center justify-between px-1">
                <span className="text-[10px] font-semibold tracking-wider text-muted-foreground uppercase">
                  Profiles
                </span>
                <span className="font-mono text-[10px] text-muted-foreground">profile.yaml</span>
              </div>

              <div className="space-y-1.5">
                {profiles.map((profile) => {
                  const isOpen = openAccordionSlug === profile.slug
                  const isEditingThisProfile =
                    activeScope === "profile" && targetProfileSlug === profile.slug
                  const isCurrentChatProfile = activeProfile?.slug === profile.slug

                  return (
                    <Collapsible
                      key={profile.slug}
                      open={isOpen}
                      onOpenChange={(nextOpen) =>
                        setOpenAccordionSlug(nextOpen ? profile.slug : null)
                      }
                      className="space-y-1"
                    >
                      <CollapsibleTrigger
                        className={cn(
                          "group/profile-acc flex w-full cursor-pointer items-center gap-2 rounded-lg border px-2.5 py-2 text-left transition-colors",
                          isEditingThisProfile
                            ? "border-primary/30 bg-primary/[0.06]"
                            : isOpen
                              ? "border-border bg-muted/50"
                              : "border-border/70 bg-muted/20 hover:bg-muted/40",
                        )}
                      >
                        <ProfileBotAvatar profile={profile} size={20} paused />
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-1.5">
                            <p className="truncate text-xs font-medium text-foreground">
                              {profile.display_name}
                            </p>
                            {isCurrentChatProfile && profiles.length > 1 && (
                              <span
                                className="size-1.5 shrink-0 rounded-full bg-primary"
                                title="Active chat profile"
                              />
                            )}
                          </div>
                          <p className="truncate font-mono text-[10px] text-muted-foreground">
                            {profile.slug}
                          </p>
                        </div>
                        <CaretRightIcon className="size-3.5 shrink-0 text-muted-foreground transition-transform group-aria-expanded/profile-acc:rotate-90" />
                      </CollapsibleTrigger>

                      <CollapsibleContent className="ml-2.5 space-y-0.5 border-l border-border/70 pl-2">
                        <nav
                          aria-label={`${profile.display_name} settings`}
                          className="space-y-0.5"
                        >
                          {PROFILE_SETTINGS_TABS.map((id) =>
                            renderProfileNavButton(profile.slug, id),
                          )}
                        </nav>
                      </CollapsibleContent>
                    </Collapsible>
                  )
                })}
              </div>
            </div>
          </aside>

          {/* Active Section Pane */}
          <section className="max-w-3xl min-w-0 space-y-4">
            <header className="space-y-1.5 border-b border-border pb-3.5">
              <div className="flex flex-wrap items-center gap-1.5">
                {activeScope === "profile" ? (
                  <Badge
                    variant="secondary"
                    className="gap-1.5 bg-primary/10 text-primary hover:bg-primary/10"
                  >
                    {targetProfile ? (
                      <ProfileBotAvatar profile={targetProfile} size={14} paused />
                    ) : (
                      <UserCircleIcon className="size-3.5" />
                    )}
                    <span>Profile · {targetDisplayName}</span>
                  </Badge>
                ) : (
                  <Badge variant="secondary" className="gap-1.5">
                    <GlobeIcon className="size-3.5" />
                    <span>Global · All profiles</span>
                  </Badge>
                )}
                <Badge variant="outline" className="font-mono text-[10px] text-muted-foreground">
                  {activeMeta.sourceFile === "account" ? "account-wide" : activeMeta.sourceFile}
                </Badge>
              </div>
              <h2 className="text-base font-semibold tracking-tight md:text-lg">
                {activeMeta.label}
              </h2>
              <p className="text-xs text-muted-foreground">{activeMeta.description}</p>
            </header>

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

            {renderSectionContent()}
          </section>
        </div>
      </div>
    </div>
  )
}
