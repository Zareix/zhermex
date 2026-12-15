import { CheckIcon, CopyIcon, KeyIcon, PlusIcon, TrashIcon } from "@phosphor-icons/react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { type FormEvent, useState } from "react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { ApiClientError, api } from "@/lib/api"

export function TokensSettingsTab({ onError }: { onError: (msg: string) => void }) {
  const queryClient = useQueryClient()
  const [tokenLabel, setTokenLabel] = useState("")
  const [newlyCreatedToken, setNewlyCreatedToken] = useState<string | null>(null)
  const [copiedToken, setCopiedToken] = useState(false)

  const tokensQuery = useQuery({
    queryKey: ["auth-tokens"],
    queryFn: api.listTokens,
  })

  const createTokenMutation = useMutation({
    mutationFn: () => api.createToken({ label: tokenLabel.trim() || "ios" }),
    onSuccess: (res) => {
      setTokenLabel("")
      setNewlyCreatedToken(res.token)
      setCopiedToken(false)
      queryClient.invalidateQueries({ queryKey: ["auth-tokens"] })
    },
    onError: (err) => {
      onError(err instanceof ApiClientError ? err.message : "Failed to create token")
    },
  })

  const revokeTokenMutation = useMutation({
    mutationFn: (id: string) => api.revokeToken(id),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["auth-tokens"] })
    },
    onError: (err) => {
      onError(err instanceof ApiClientError ? err.message : "Failed to revoke token")
    },
  })

  return (
    <div className="space-y-4">
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Create API Token</CardTitle>
          <CardDescription>
            Issue an opaque Bearer token (<code>Authorization: Bearer zmx_...</code>) for iOS or
            scripts.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-3">
          <form
            className="flex flex-wrap items-end gap-2"
            onSubmit={(e: FormEvent) => {
              e.preventDefault()
              createTokenMutation.mutate()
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
                  navigator.clipboard
                    .writeText(newlyCreatedToken)
                    .then(() => {
                      setCopiedToken(true)
                      setTimeout(() => setCopiedToken(false), 2000)
                    })
                    .catch(() => {
                      onError("Failed to copy token to clipboard")
                    })
                }}
              >
                {copiedToken ? (
                  <CheckIcon className="size-3.5" />
                ) : (
                  <CopyIcon className="size-3.5" />
                )}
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
          {(tokensQuery.data ?? []).length === 0 ? (
            <p className="text-xs text-muted-foreground">No active sessions or API tokens.</p>
          ) : (
            (tokensQuery.data ?? []).map((tok) => (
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
                  aria-label={`Revoke token ${tok.label}`}
                  onClick={() => {
                    if (!window.confirm(`Revoke token "${tok.label}"?`)) return
                    revokeTokenMutation.mutate(tok.id)
                  }}
                >
                  <TrashIcon className="size-4 text-muted-foreground hover:text-destructive" />
                </Button>
              </div>
            ))
          )}
        </CardContent>
      </Card>
    </div>
  )
}
