import {
  BellIcon,
  CheckIcon,
  CopyIcon,
  FloppyDiskIcon,
  KeyIcon,
  PlusIcon,
  TrashIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type FormEvent, useEffect, useState } from "react";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Skeleton } from "@/components/ui/skeleton";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Textarea } from "@/components/ui/textarea";
import { ApiClientError, api } from "@/lib/api";

export function SettingsPage() {
  const queryClient = useQueryClient();
  const [profileYaml, setProfileYaml] = useState("");
  const [globalYaml, setGlobalYaml] = useState("");
  const [profileDirty, setProfileDirty] = useState(false);
  const [globalDirty, setGlobalDirty] = useState(false);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  // Tokens state
  const [tokenLabel, setTokenLabel] = useState("");
  const [newlyCreatedToken, setNewlyCreatedToken] = useState<string | null>(null);
  const [copiedToken, setCopiedToken] = useState(false);

  const configQuery = useQuery({
    queryKey: ["config"],
    queryFn: api.getConfig,
  });

  const tokensQuery = useQuery({
    queryKey: ["auth-tokens"],
    queryFn: api.listTokens,
  });

  useEffect(() => {
    if (configQuery.data) {
      if (!profileDirty) setProfileYaml(configQuery.data.profile_yaml);
      if (!globalDirty) setGlobalYaml(configQuery.data.global_yaml);
    }
  }, [configQuery.data, profileDirty, globalDirty]);

  const saveConfigMutation = useMutation({
    mutationFn: ({ scope, yaml }: { scope: "profile" | "global"; yaml: string }) =>
      api.putConfig(scope, yaml),
    onSuccess: (updated, vars) => {
      queryClient.setQueryData(["config"], updated);
      if (vars.scope === "profile") setProfileDirty(false);
      if (vars.scope === "global") setGlobalDirty(false);
      setErrorMsg(null);
      setStatusMsg(`Saved ${vars.scope}.yaml (validated & backed up).`);
      setTimeout(() => setStatusMsg(null), 3000);
    },
    onError: (err) => {
      setStatusMsg(null);
      setErrorMsg(err instanceof ApiClientError ? err.message : "Failed to save config");
    },
  });

  const testNotifyMutation = useMutation({
    mutationFn: (notifier?: string) => api.testNotify({ notifier }),
    onSuccess: (res) => {
      setErrorMsg(null);
      setStatusMsg(`Test notification sent via '${res.notifier}'.`);
      setTimeout(() => setStatusMsg(null), 3000);
    },
    onError: (err) => {
      setStatusMsg(null);
      setErrorMsg(err instanceof ApiClientError ? err.message : "Notification failed");
    },
  });

  const createTokenMutation = useMutation({
    mutationFn: () => api.createToken({ label: tokenLabel.trim() || "ios" }),
    onSuccess: (res) => {
      setTokenLabel("");
      setNewlyCreatedToken(res.token);
      setCopiedToken(false);
      queryClient.invalidateQueries({ queryKey: ["auth-tokens"] });
    },
    onError: (err) => {
      setErrorMsg(err instanceof ApiClientError ? err.message : "Failed to create token");
    },
  });

  const revokeTokenMutation = useMutation({
    mutationFn: (id: string) => api.revokeToken(id),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["auth-tokens"] });
    },
  });

  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-4 pb-[max(1rem,env(safe-area-inset-bottom))] md:p-6">
      <div className="mx-auto max-w-4xl space-y-4">
        <div>
          <h1 className="text-lg font-semibold tracking-tight md:text-xl">Settings</h1>
          <p className="text-xs text-muted-foreground">
            Manage YAML configuration (with schema validation & automatic backups), Bark/webhook
            notifications, and Bearer API tokens for iOS or CLI clients.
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

        <Tabs defaultValue="profile">
          <TabsList>
            <TabsTrigger value="profile">Profile YAML</TabsTrigger>
            <TabsTrigger value="global">Global YAML</TabsTrigger>
            <TabsTrigger value="notifications">Notifications</TabsTrigger>
            <TabsTrigger value="tokens">API Tokens</TabsTrigger>
          </TabsList>

          <TabsContent value="profile" className="mt-3">
            {configQuery.isLoading ? (
              <Skeleton className="h-80 w-full rounded-xl" />
            ) : (
              <Card>
                <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-2">
                  <div>
                    <CardTitle className="font-mono text-sm">profile.yaml</CardTitle>
                    <CardDescription>
                      Model selection, context budgets, tool timeouts, profile env vars, and MCP
                      servers.
                    </CardDescription>
                  </div>
                  <Button
                    size="sm"
                    disabled={!profileDirty || saveConfigMutation.isPending}
                    onClick={() =>
                      saveConfigMutation.mutate({ scope: "profile", yaml: profileYaml })
                    }
                  >
                    <FloppyDiskIcon className="size-4" />
                    <span>Save profile.yaml</span>
                  </Button>
                </CardHeader>
                <CardContent>
                  <Textarea
                    value={profileYaml}
                    onChange={(e) => {
                      setProfileYaml(e.target.value);
                      setProfileDirty(true);
                    }}
                    rows={18}
                    className="min-h-80 font-mono text-base md:text-xs"
                  />
                </CardContent>
              </Card>
            )}
          </TabsContent>

          <TabsContent value="global" className="mt-3">
            {configQuery.isLoading ? (
              <Skeleton className="h-80 w-full rounded-xl" />
            ) : (
              <Card>
                <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-2">
                  <div>
                    <CardTitle className="font-mono text-sm">config.yaml</CardTitle>
                    <CardDescription>
                      Shared providers & webhook notifiers. Reference secrets with{" "}
                      <code>{"${ENV_VAR}"}</code>.
                    </CardDescription>
                  </div>
                  <Button
                    size="sm"
                    disabled={!globalDirty || saveConfigMutation.isPending}
                    onClick={() =>
                      saveConfigMutation.mutate({ scope: "global", yaml: globalYaml })
                    }
                  >
                    <FloppyDiskIcon className="size-4" />
                    <span>Save & reload</span>
                  </Button>
                </CardHeader>
                <CardContent>
                  <Textarea
                    value={globalYaml}
                    onChange={(e) => {
                      setGlobalYaml(e.target.value);
                      setGlobalDirty(true);
                    }}
                    rows={18}
                    className="min-h-80 font-mono text-base md:text-xs"
                  />
                </CardContent>
              </Card>
            )}
          </TabsContent>

          <TabsContent value="notifications" className="mt-3">
            <Card>
              <CardHeader>
                <CardTitle className="text-base">Webhooks & Bark</CardTitle>
                <CardDescription>
                  Configure notifiers under <code>notifiers:</code> in <code>config.yaml</code> (use{" "}
                  <code>{"${BARK_WEBHOOK_URL}"}</code> for Bark) and test delivery here.
                </CardDescription>
              </CardHeader>
              <CardContent className="space-y-3">
                {(configQuery.data?.notifiers ?? []).length === 0 ? (
                  <p className="text-xs text-muted-foreground">
                    No notifiers configured yet in <code>config.yaml</code>.
                  </p>
                ) : (
                  <div className="flex flex-wrap gap-2">
                    {configQuery.data!.notifiers.map((name) => (
                      <Button
                        key={name}
                        variant="outline"
                        size="sm"
                        disabled={testNotifyMutation.isPending}
                        onClick={() => testNotifyMutation.mutate(name)}
                      >
                        <BellIcon className="size-4" />
                        <span>Test &ldquo;{name}&rdquo;</span>
                      </Button>
                    ))}
                  </div>
                )}
              </CardContent>
            </Card>
          </TabsContent>

          <TabsContent value="tokens" className="mt-3 space-y-4">
            <Card>
              <CardHeader>
                <CardTitle className="text-base">Create API Token</CardTitle>
                <CardDescription>
                  Issue an opaque Bearer token (<code>Authorization: Bearer zmx_...</code>) for iOS
                  or scripts.
                </CardDescription>
              </CardHeader>
              <CardContent className="space-y-3">
                <form
                  className="flex flex-wrap items-end gap-2"
                  onSubmit={(e: FormEvent) => {
                    e.preventDefault();
                    createTokenMutation.mutate();
                  }}
                >
                  <div className="min-w-48 flex-1 space-y-1.5">
                    <Label htmlFor="token-label">Label</Label>
                    <Input
                      id="token-label"
                      value={tokenLabel}
                      onChange={(e) => setTokenLabel(e.target.value)}
                      placeholder="iPhone 16 Pro"
                    />
                  </div>
                  <Button type="submit" size="sm" disabled={createTokenMutation.isPending}>
                    <PlusIcon className="size-4" />
                    <span>Generate token</span>
                  </Button>
                </form>

                {newlyCreatedToken && (
                  <div className="flex items-center justify-between gap-2 rounded-lg border border-primary/40 bg-primary/10 px-3 py-2 text-xs">
                    <code className="truncate font-mono">{newlyCreatedToken}</code>
                    <Button
                      size="xs"
                      variant="secondary"
                      onClick={() => {
                        navigator.clipboard.writeText(newlyCreatedToken);
                        setCopiedToken(true);
                        setTimeout(() => setCopiedToken(false), 2000);
                      }}
                    >
                      {copiedToken ? <CheckIcon className="size-3.5" /> : <CopyIcon className="size-3.5" />}
                      <span>{copiedToken ? "Copied" : "Copy"}</span>
                    </Button>
                  </div>
                )}
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle className="text-base">Active Sessions & Tokens</CardTitle>
              </CardHeader>
              <CardContent className="space-y-2">
                {(tokensQuery.data ?? []).map((tok) => (
                  <div
                    key={tok.id}
                    className="flex items-center justify-between gap-2 rounded-lg border border-border px-3 py-2 text-xs"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-2 font-medium">
                        <KeyIcon className="size-3.5 text-muted-foreground" />
                        <span className="truncate">{tok.label}</span>
                        {tok.expires_at ? (
                          <Badge variant="outline" className="font-mono text-[10px]">
                            exp {tok.expires_at.slice(0, 10)}
                          </Badge>
                        ) : (
                          <Badge variant="secondary" className="text-[10px]">
                            never expires
                          </Badge>
                        )}
                      </div>
                      <p className="mt-0.5 text-[11px] text-muted-foreground">
                        Created {tok.created_at.slice(0, 10)}
                        {tok.last_used_at ? ` · Last used ${tok.last_used_at.slice(0, 10)}` : ""}
                      </p>
                    </div>
                    <Button
                      variant="ghost"
                      size="icon-sm"
                      title="Revoke token"
                      onClick={() => revokeTokenMutation.mutate(tok.id)}
                    >
                      <TrashIcon className="size-4 text-muted-foreground hover:text-destructive" />
                    </Button>
                  </div>
                ))}
              </CardContent>
            </Card>
          </TabsContent>
        </Tabs>
      </div>
    </div>
  );
}
