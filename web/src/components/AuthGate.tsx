import { BrainIcon } from "@phosphor-icons/react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { type FormEvent, useState } from "react"

import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { ApiClientError, api } from "@/lib/api"

interface AuthGateProps {
  needsSetup: boolean
}

export function AuthGate({ needsSetup }: AuthGateProps) {
  const queryClient = useQueryClient()
  const [username, setUsername] = useState("")
  const [password, setPassword] = useState("")
  const [profileSlug, setProfileSlug] = useState("default")
  const [error, setError] = useState<string | null>(null)

  const authMutation = useMutation({
    mutationFn: async () => {
      if (needsSetup) {
        return api.setup({
          username,
          password,
          profile_slug: profileSlug || "default",
          profile_name: profileSlug === "default" ? "Default" : profileSlug,
        })
      }
      return api.login({ username, password, label: "webapp" })
    },
    onSuccess: (data) => {
      setError(null)
      // Desktop shell: persist the token in the OS keychain.
      void window.zhermexDesktop?.saveToken(data.token)
      queryClient.invalidateQueries({ queryKey: ["auth-status"] })
    },
    onError: (err) => {
      if (err instanceof ApiClientError) {
        setError(err.message)
      } else {
        setError("Authentication failed")
      }
    },
  })

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault()
    setError(null)
    authMutation.mutate()
  }

  return (
    <div className="flex min-h-dvh items-center justify-center bg-background p-4">
      <Card className="w-full max-w-sm">
        <CardHeader className="space-y-2">
          <div className="flex items-center gap-2 text-foreground">
            <div className="flex size-8 items-center justify-center rounded-md bg-primary text-primary-foreground">
              <BrainIcon className="size-4.5" weight="duotone" />
            </div>
            <span className="text-lg font-semibold tracking-tight">Zhermex</span>
          </div>
          <CardTitle className="pt-2 text-base">
            {needsSetup ? "Initial Setup" : "Sign in"}
          </CardTitle>
          <CardDescription>
            {needsSetup
              ? "Create your admin account and initial isolated profile."
              : "Enter your credentials to access your Zhermex workspace."}
          </CardDescription>
        </CardHeader>
        <CardContent>
          <form onSubmit={handleSubmit} className="space-y-4">
            <div className="space-y-1.5">
              <label htmlFor="username" className="text-xs font-medium text-muted-foreground">
                Username
              </label>
              <Input
                id="username"
                autoComplete="username"
                required
                value={username}
                onChange={(e) => setUsername(e.target.value)}
                placeholder="raphael"
              />
            </div>

            <div className="space-y-1.5">
              <label htmlFor="password" className="text-xs font-medium text-muted-foreground">
                Password
              </label>
              <Input
                id="password"
                type="password"
                autoComplete={needsSetup ? "new-password" : "current-password"}
                required
                minLength={6}
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder="••••••••"
              />
            </div>

            {needsSetup && (
              <div className="space-y-1.5">
                <label htmlFor="profile" className="text-xs font-medium text-muted-foreground">
                  Initial profile slug
                </label>
                <Input
                  id="profile"
                  value={profileSlug}
                  onChange={(e) => setProfileSlug(e.target.value)}
                  placeholder="default"
                />
              </div>
            )}

            {error && (
              <div className="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive">
                {error}
              </div>
            )}

            <Button type="submit" className="w-full" disabled={authMutation.isPending}>
              {authMutation.isPending
                ? "Please wait..."
                : needsSetup
                  ? "Create account"
                  : "Sign in"}
            </Button>
          </form>
        </CardContent>
      </Card>
    </div>
  )
}
