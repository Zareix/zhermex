import { CaretDownIcon } from "@phosphor-icons/react"
import { useQuery } from "@tanstack/react-query"
import { useMemo, useState } from "react"

import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { InputGroupButton } from "@/components/ui/input-group"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { type ProviderModelInfo, api } from "@/lib/api"

export function useProviderModels(provider: string) {
  return useQuery({
    queryKey: ["provider-models", provider],
    queryFn: () => api.listProviderModels(provider),
    enabled: Boolean(provider),
    staleTime: 5 * 60 * 1000,
    refetchOnMount: "always",
    retry: false,
  })
}

function buildModelOptions(
  models: ProviderModelInfo[],
  currentValue: string,
  defaultModel?: string,
): ProviderModelInfo[] {
  const result = [...models]
  const existing = new Set(models.map((m) => m.id))
  if (defaultModel && !existing.has(defaultModel)) {
    result.unshift({ id: defaultModel, name: null, owned_by: null, context_window: null })
    existing.add(defaultModel)
  }
  if (currentValue && !existing.has(currentValue)) {
    result.unshift({ id: currentValue, name: null, owned_by: null, context_window: null })
  }
  return result
}

/**
 * Settings form control for selecting a model ID.
 * Renders a shadcn Base UI Select when the provider exposes `/models`,
 * and falls back gracefully to a free-text Input otherwise.
 */
export function ProviderModelField({
  id,
  provider,
  value,
  onChange,
  onBlur,
  placeholder = "deepseek-v4.1-flash",
}: {
  id: string
  provider: string
  value: string
  onChange: (value: string) => void
  onBlur?: () => void
  placeholder?: string
}) {
  const [customMode, setCustomMode] = useState(false)
  const query = useProviderModels(provider)
  const fetched = query.data?.supported ? query.data.models : []
  const hasList = fetched.length > 0

  const options = useMemo(() => buildModelOptions(fetched, value), [fetched, value])
  const items = useMemo(
    () => Object.fromEntries(options.map((m) => [m.id, m.name ?? m.id])),
    [options],
  )

  if (!hasList || customMode) {
    return (
      <div className="space-y-1">
        <Input
          id={id}
          value={value}
          onBlur={onBlur}
          onChange={(e) => onChange(e.target.value)}
          placeholder={placeholder}
        />
        {hasList && (
          <button
            type="button"
            onClick={() => setCustomMode(false)}
            className="text-[11px] text-muted-foreground underline underline-offset-2 hover:text-foreground"
          >
            Choose from provider list ({fetched.length})
          </button>
        )}
      </div>
    )
  }

  return (
    <div className="space-y-1">
      <Select
        value={value}
        items={items}
        onValueChange={(val) => {
          if (val) onChange(val)
        }}
      >
        <SelectTrigger id={id} className="w-full">
          <SelectValue placeholder={placeholder} />
        </SelectTrigger>
        <SelectContent className="max-h-72">
          {options.map((m) => (
            <SelectItem key={m.id} value={m.id}>
              <span className="truncate">{m.name ?? m.id}</span>
              {m.name && (
                <span className="ml-1.5 font-mono text-[11px] text-muted-foreground">{m.id}</span>
              )}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <button
        type="button"
        onClick={() => setCustomMode(true)}
        className="text-[11px] text-muted-foreground underline underline-offset-2 hover:text-foreground"
      >
        Enter custom model ID
      </button>
    </div>
  )
}

/**
 * Official shadcn/ui AI Elements Model Selector pattern
 * (DropdownMenu inside InputGroupAddon with InputGroupButton trigger).
 */
export function ChatModelSelector({
  provider,
  value,
  defaultModel,
  onChange,
  disabled = false,
}: {
  provider: string
  value: string
  defaultModel: string
  onChange: (modelId: string) => void
  disabled?: boolean
}) {
  const query = useProviderModels(provider)
  const fetched = query.data?.supported ? query.data.models : []
  const options = useMemo(
    () => buildModelOptions(fetched, value, defaultModel),
    [fetched, value, defaultModel],
  )
  const canSwitch = fetched.length > 0
  const activeOption = options.find((m) => m.id === value)
  const activeLabel = activeOption?.name ?? value

  if (!activeLabel) {
    return null
  }

  if (!canSwitch) {
    return (
      <InputGroupButton
        type="button"
        size="sm"
        variant="ghost"
        disabled
        className="max-w-48 font-mono text-xs text-muted-foreground"
        title={provider ? `${provider} · ${activeLabel}` : activeLabel}
      >
        <span className="truncate">{activeLabel}</span>
      </InputGroupButton>
    )
  }

  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        disabled={disabled}
        render={
          <InputGroupButton
            type="button"
            size="sm"
            variant="ghost"
            aria-label="Select model"
            className="max-w-52 gap-1 text-xs text-muted-foreground hover:text-foreground"
          />
        }
      >
        <span className="truncate">{activeLabel}</span>
        <CaretDownIcon className="size-3.5 shrink-0 opacity-70" />
      </DropdownMenuTrigger>
      <DropdownMenuContent side="top" align="start" className="max-h-72 w-72">
        <DropdownMenuGroup>
          <DropdownMenuLabel className="font-mono text-[11px]">{provider}</DropdownMenuLabel>
          <DropdownMenuRadioGroup value={value} onValueChange={onChange}>
            {options.map((m) => (
              <DropdownMenuRadioItem key={m.id} value={m.id} closeOnClick>
                <div className="flex min-w-0 flex-1 items-center justify-between gap-2">
                  <span className="truncate">{m.name ?? m.id}</span>
                  {m.id === defaultModel && (
                    <span className="shrink-0 rounded bg-muted px-1 py-0.5 text-[10px] text-muted-foreground">
                      default
                    </span>
                  )}
                </div>
              </DropdownMenuRadioItem>
            ))}
          </DropdownMenuRadioGroup>
        </DropdownMenuGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
