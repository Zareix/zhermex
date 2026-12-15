import {
  CheckIcon,
  CopyIcon,
  EyeIcon,
  EyeSlashIcon,
  FloppyDiskIcon,
  KeyIcon,
  LockKeyIcon,
  MagnifyingGlassIcon,
  PencilSimpleIcon,
  PlusIcon,
  TrashIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { type FormEvent, useState } from "react"

import { Alert, AlertDescription } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  ResponsiveDialog,
  ResponsiveDialogBody,
  ResponsiveDialogContent,
  ResponsiveDialogDescription,
  ResponsiveDialogFooter,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
} from "@/components/ui/responsive-dialog"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import {
  ApiClientError,
  api,
  type ConfigResponse,
  type ProfileConfig,
  type SecretMetadata,
  type SecretsProviderKind,
  type SecretsToolConfig,
} from "@/lib/api"

const PROVIDER_ITEMS = [
  { value: "none", label: "Disabled (runtime request_secret only)" },
  { value: "builtin", label: "Built-in AES-256-GCM Vault (state.db)" },
  { value: "openbao", label: "OpenBao / Vault KV v2 Sidecar" },
] as const

const DEFAULT_SECRETS_CONFIG: SecretsToolConfig = {
  provider: "none",
  key: null,
  url: "",
  token: "",
  mount: "secret",
  path_prefix: "",
  namespace: null,
}

export function SecretsSettingsTab({
  data,
  profileSlug,
  isSaving,
  onSaveProfile,
  onFlash,
  onError,
}: {
  data: ConfigResponse
  profileSlug?: string
  isSaving: boolean
  onSaveProfile: (profile: ProfileConfig) => Promise<void>
  onFlash: (msg: string) => void
  onError: (msg: string) => void
}) {
  const queryClient = useQueryClient()
  const secretsQueryKey = ["secrets", profileSlug ?? "__active__"] as const
  const initial = data.profile.tools.secrets ?? DEFAULT_SECRETS_CONFIG

  const [provider, setProvider] = useState<SecretsProviderKind>(initial.provider)
  const [builtinKey, setBuiltinKey] = useState(initial.key ?? "")
  const [url, setUrl] = useState(initial.url)
  const [token, setToken] = useState(initial.token)
  const [mount, setMount] = useState(initial.mount || "secret")
  const [pathPrefix, setPathPrefix] = useState(initial.path_prefix)
  const [namespace, setNamespace] = useState(initial.namespace ?? "")

  const [dialogOpen, setDialogOpen] = useState(false)
  const [editingName, setEditingName] = useState<string | null>(null)
  const [secretName, setSecretName] = useState("")
  const [secretValue, setSecretValue] = useState("")
  const [secretDesc, setSecretDesc] = useState("")
  const [revealValue, setRevealValue] = useState(false)
  const [copiedKey, setCopiedKey] = useState<string | null>(null)
  const [searchQuery, setSearchQuery] = useState("")

  const secretsQuery = useQuery({
    queryKey: secretsQueryKey,
    queryFn: () => api.listSecrets(undefined, profileSlug),
  })

  const saveSecretMutation = useMutation({
    mutationFn: () =>
      api.putSecret(
        secretName.trim(),
        {
          ...(secretValue ? { value: secretValue } : {}),
          description: secretDesc.trim(),
        },
        profileSlug,
      ),
    onSuccess: (meta) => {
      setDialogOpen(false)
      setSecretName("")
      setSecretValue("")
      setSecretDesc("")
      setEditingName(null)
      setRevealValue(false)
      queryClient.invalidateQueries({ queryKey: secretsQueryKey })
      onFlash(`Secret '${meta.name}' saved.`)
    },
    onError: (err) => {
      onError(err instanceof ApiClientError ? err.message : "Failed to save secret")
    },
  })

  const deleteSecretMutation = useMutation({
    mutationFn: (name: string) => api.deleteSecret(name, profileSlug),
    onSuccess: (_, name) => {
      queryClient.invalidateQueries({ queryKey: secretsQueryKey })
      onFlash(`Secret '${name}' deleted.`)
    },
    onError: (err) => {
      onError(err instanceof ApiClientError ? err.message : "Failed to delete secret")
    },
  })

  const handleSaveProvider = async (e: FormEvent) => {
    e.preventDefault()
    const nextProfile: ProfileConfig = {
      ...data.profile,
      tools: {
        ...data.profile.tools,
        secrets: {
          provider,
          key: builtinKey.trim() || null,
          url: url.trim(),
          token: token.trim(),
          mount: mount.trim() || "secret",
          path_prefix: pathPrefix.trim(),
          namespace: namespace.trim() || null,
        },
      },
    }
    await onSaveProfile(nextProfile)
    queryClient.invalidateQueries({ queryKey: secretsQueryKey })
  }

  const openCreateDialog = () => {
    setEditingName(null)
    setSecretName("")
    setSecretValue("")
    setSecretDesc("")
    setRevealValue(false)
    setDialogOpen(true)
  }

  const openEditDialog = (item: SecretMetadata) => {
    setEditingName(item.name)
    setSecretName(item.name)
    setSecretValue("")
    setSecretDesc(item.description ?? "")
    setRevealValue(false)
    setDialogOpen(true)
  }

  const copyConfigRef = (name: string) => {
    const snippet = `\${SECRET:${name}}`
    navigator.clipboard
      .writeText(snippet)
      .then(() => {
        setCopiedKey(name)
        setTimeout(() => setCopiedKey(null), 2000)
      })
      .catch(() => onError("Failed to copy secret reference"))
  }

  const activeServerProvider = secretsQuery.data?.provider ?? initial.provider
  const allSecrets = secretsQuery.data?.secrets ?? []
  const searchTokens = searchQuery.trim().toLowerCase().split(/\s+/).filter(Boolean)
  const filteredSecrets =
    searchTokens.length === 0
      ? allSecrets
      : allSecrets.filter((item) => {
          const hayName = item.name.toLowerCase()
          const hayDesc = (item.description ?? "").toLowerCase()
          return searchTokens.every((t) => hayName.includes(t) || hayDesc.includes(t))
        })

  return (
    <div className="space-y-4">
      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2 text-base">
            <LockKeyIcon className="size-4" weight="duotone" />
            <span>Secret Vault Provider</span>
          </CardTitle>
          <CardDescription>
            Store per-profile secrets in an encrypted built-in vault or an OpenBao / Vault KV v2
            sidecar. Reference them anywhere in <code>profile.yaml</code> (MCP servers, env, web
            tools) as <code>{"${SECRET:name}"}</code>, or let the agent load them on demand into
            runtime environment variables without exposing values to the LLM.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <form onSubmit={handleSaveProvider} className="space-y-4">
            <div className="space-y-1.5">
              <Label htmlFor="secrets-provider">Backend</Label>
              <Select
                value={provider}
                items={PROVIDER_ITEMS}
                onValueChange={(val) => {
                  if (val === "none" || val === "builtin" || val === "openbao") {
                    setProvider(val)
                  }
                }}
              >
                <SelectTrigger id="secrets-provider" className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {PROVIDER_ITEMS.map((item) => (
                    <SelectItem key={item.value} value={item.value}>
                      {item.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>

            {provider === "builtin" && (
              <div className="space-y-1.5">
                <Label htmlFor="secrets-builtin-key">Master Key Reference (optional)</Label>
                <Input
                  id="secrets-builtin-key"
                  value={builtinKey}
                  onChange={(e) => setBuiltinKey(e.target.value)}
                  placeholder="${ZHERMEX_SECRETS_KEY} (leave empty to use ZHERMEX_SECRETS_KEY env)"
                  className="font-mono text-base md:text-sm"
                />
                <p className="text-[11px] text-muted-foreground">
                  Secrets are encrypted at rest with AES-256-GCM inside this profile&apos;s{" "}
                  <code>state.db</code>. Set <code>ZHERMEX_SECRETS_KEY</code> in your host
                  environment (e.g. via <code>sops-nix</code> or Docker secrets).
                </p>
              </div>
            )}

            {provider === "openbao" && (
              <div className="grid gap-3 sm:grid-cols-2">
                <div className="space-y-1.5 sm:col-span-2">
                  <Label htmlFor="openbao-url">OpenBao / Vault URL</Label>
                  <Input
                    id="openbao-url"
                    value={url}
                    onChange={(e) => setUrl(e.target.value)}
                    placeholder="http://127.0.0.1:8200"
                    className="font-mono text-base md:text-sm"
                  />
                </div>
                <div className="space-y-1.5 sm:col-span-2">
                  <Label htmlFor="openbao-token">Scoped Token</Label>
                  <Input
                    id="openbao-token"
                    value={token}
                    onChange={(e) => setToken(e.target.value)}
                    placeholder="${OPENBAO_TOKEN}"
                    className="font-mono text-base md:text-sm"
                  />
                  <p className="text-[11px] text-muted-foreground">
                    Prefer an env placeholder like <code>{"${OPENBAO_TOKEN}"}</code>; literal values
                    are redacted in API reads.
                  </p>
                </div>
                <div className="space-y-1.5">
                  <Label htmlFor="openbao-mount">KV v2 Mount</Label>
                  <Input
                    id="openbao-mount"
                    value={mount}
                    onChange={(e) => setMount(e.target.value)}
                    placeholder="secret"
                    className="font-mono text-base md:text-sm"
                  />
                </div>
                <div className="space-y-1.5">
                  <Label htmlFor="openbao-prefix">Path Prefix (profile isolation)</Label>
                  <Input
                    id="openbao-prefix"
                    value={pathPrefix}
                    onChange={(e) => setPathPrefix(e.target.value)}
                    placeholder="zhermex/default"
                    className="font-mono text-base md:text-sm"
                  />
                </div>
                <div className="space-y-1.5 sm:col-span-2">
                  <Label htmlFor="openbao-ns">Namespace (optional)</Label>
                  <Input
                    id="openbao-ns"
                    value={namespace}
                    onChange={(e) => setNamespace(e.target.value)}
                    placeholder="homelab"
                    className="font-mono text-base md:text-sm"
                  />
                </div>
              </div>
            )}

            <div className="flex justify-end">
              <Button type="submit" size="sm" disabled={isSaving}>
                <FloppyDiskIcon className="size-4" />
                <span>{isSaving ? "Saving..." : "Save provider settings"}</span>
              </Button>
            </div>
          </form>
        </CardContent>
      </Card>

      <Card>
        <CardHeader className="flex flex-row items-start justify-between gap-3">
          <div className="space-y-1">
            <CardTitle className="flex items-center gap-2 text-base">
              <KeyIcon className="size-4" />
              <span>Stored Secrets</span>
              <Badge variant={activeServerProvider === "none" ? "outline" : "secondary"}>
                {activeServerProvider}
              </Badge>
            </CardTitle>
            <CardDescription>
              Values are write-only and never returned to the browser. Interactive{" "}
              <code>request_secret</code> prompts work even when persistent storage is disabled.
            </CardDescription>
          </div>
          {activeServerProvider !== "none" && secretsQuery.data?.configured && (
            <Button size="sm" onClick={openCreateDialog}>
              <PlusIcon className="size-4" />
              <span>Add secret</span>
            </Button>
          )}
        </CardHeader>
        <CardContent className="space-y-3">
          {secretsQuery.data?.error && (
            <Alert variant="destructive">
              <WarningCircleIcon className="size-4" />
              <AlertDescription>{secretsQuery.data.error}</AlertDescription>
            </Alert>
          )}

          {activeServerProvider === "none" ? (
            <p className="text-xs text-muted-foreground">
              Select <strong>Built-in AES-256-GCM Vault</strong> or{" "}
              <strong>OpenBao / Vault KV v2</strong> above and save to enable persistent secrets.
            </p>
          ) : allSecrets.length === 0 ? (
            <p className="text-xs text-muted-foreground">No secrets stored for this profile yet.</p>
          ) : (
            <div className="space-y-3">
              <div className="relative">
                <MagnifyingGlassIcon className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
                <Input
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  placeholder="Search secrets by name or description..."
                  className="pl-8 text-base md:text-sm"
                  aria-label="Search secrets"
                />
              </div>

              {filteredSecrets.length === 0 ? (
                <p className="text-xs text-muted-foreground">
                  No secrets matching &ldquo;{searchQuery.trim()}&rdquo;.
                </p>
              ) : (
                <div className="space-y-2">
                  {filteredSecrets.map((item) => (
                    <div
                      key={item.name}
                      className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border px-3 py-2 text-xs"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2 font-medium">
                          <code className="font-mono text-foreground">{item.name}</code>
                          <Badge variant="outline" className="font-mono text-[10px]">
                            {`\${SECRET:${item.name}}`}
                          </Badge>
                        </div>
                        {item.description ? (
                          <p className="mt-1 text-xs text-foreground/80">{item.description}</p>
                        ) : (
                          <p className="mt-1 text-[11px] text-muted-foreground italic">
                            No description — add context to improve agent search
                          </p>
                        )}
                        {item.updated_at && (
                          <p className="mt-0.5 text-[11px] text-muted-foreground">
                            Updated {item.updated_at.slice(0, 10)}
                          </p>
                        )}
                      </div>
                      <div className="flex items-center gap-1">
                        <Button
                          variant="ghost"
                          size="xs"
                          onClick={() => copyConfigRef(item.name)}
                          title="Copy ${SECRET:...} reference"
                        >
                          {copiedKey === item.name ? (
                            <CheckIcon className="size-3.5" />
                          ) : (
                            <CopyIcon className="size-3.5" />
                          )}
                          <span>{copiedKey === item.name ? "Copied" : "Copy ref"}</span>
                        </Button>
                        <Button
                          variant="ghost"
                          size="icon-sm"
                          title="Edit description or rotate secret"
                          onClick={() => openEditDialog(item)}
                        >
                          <PencilSimpleIcon className="size-4 text-muted-foreground" />
                        </Button>
                        <Button
                          variant="ghost"
                          size="icon-sm"
                          title="Delete secret"
                          onClick={() => {
                            if (!window.confirm(`Delete secret '${item.name}'?`)) return
                            deleteSecretMutation.mutate(item.name)
                          }}
                        >
                          <TrashIcon className="size-4 text-muted-foreground hover:text-destructive" />
                        </Button>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </CardContent>
      </Card>

      <ResponsiveDialog open={dialogOpen} onOpenChange={setDialogOpen}>
        <ResponsiveDialogContent className="sm:max-w-md">
          <form
            onSubmit={(e) => {
              e.preventDefault()
              if (!secretName.trim()) return
              if (editingName === null && !secretValue) return
              saveSecretMutation.mutate()
            }}
          >
            <ResponsiveDialogHeader>
              <ResponsiveDialogTitle>
                {editingName ? `Edit secret '${editingName}'` : "Add secret"}
              </ResponsiveDialogTitle>
              <ResponsiveDialogDescription>
                {editingName
                  ? "Update the description for search/context, or enter a new value to rotate the secret."
                  : "Stored encrypted and never echoed back to the UI or LLM."}
              </ResponsiveDialogDescription>
            </ResponsiveDialogHeader>
            <ResponsiveDialogBody className="space-y-3 py-3">
              <div className="space-y-1.5">
                <Label htmlFor="dialog-secret-name">Name</Label>
                <Input
                  id="dialog-secret-name"
                  value={secretName}
                  onChange={(e) => setSecretName(e.target.value)}
                  disabled={editingName !== null}
                  placeholder="GITHUB_TOKEN"
                  autoComplete="off"
                  spellCheck={false}
                  className="font-mono text-base md:text-sm"
                />
                <p className="text-[11px] text-muted-foreground">
                  Allowed characters: <code>A-Z a-z 0-9 _ - .</code>
                </p>
              </div>
              <div className="space-y-1.5">
                <Label htmlFor="dialog-secret-value">
                  {editingName ? "New value (optional — leave blank to keep current)" : "Value"}
                </Label>
                <div className="relative">
                  <Input
                    id="dialog-secret-value"
                    type={revealValue ? "text" : "password"}
                    value={secretValue}
                    onChange={(e) => setSecretValue(e.target.value)}
                    placeholder={
                      editingName ? "Leave blank to keep existing value" : "Enter secret value"
                    }
                    autoComplete="off"
                    spellCheck={false}
                    className="pr-9 font-mono text-base md:text-sm"
                  />
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-xs"
                    className="absolute top-1/2 right-1.5 -translate-y-1/2 text-muted-foreground"
                    onClick={() => setRevealValue((r) => !r)}
                    aria-label={revealValue ? "Hide value" : "Show value"}
                    tabIndex={-1}
                  >
                    {revealValue ? (
                      <EyeSlashIcon className="size-3.5" />
                    ) : (
                      <EyeIcon className="size-3.5" />
                    )}
                  </Button>
                </div>
              </div>
              <div className="space-y-1.5">
                <Label htmlFor="dialog-secret-desc">Description (context &amp; search)</Label>
                <Input
                  id="dialog-secret-desc"
                  value={secretDesc}
                  onChange={(e) => setSecretDesc(e.target.value)}
                  placeholder="e.g. GitHub PAT with repo scope for PR reviews and MCP"
                  className="text-base md:text-sm"
                />
              </div>
            </ResponsiveDialogBody>
            <ResponsiveDialogFooter>
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => setDialogOpen(false)}
              >
                Cancel
              </Button>
              <Button
                type="submit"
                size="sm"
                disabled={
                  saveSecretMutation.isPending ||
                  !secretName.trim() ||
                  (editingName === null && !secretValue)
                }
              >
                {saveSecretMutation.isPending ? "Saving..." : "Save secret"}
              </Button>
            </ResponsiveDialogFooter>
          </form>
        </ResponsiveDialogContent>
      </ResponsiveDialog>
    </div>
  )
}
