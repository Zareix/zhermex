import { ChatCircleTextIcon, MagnifyingGlassIcon } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import {
  ResponsiveDialog,
  ResponsiveDialogBody,
  ResponsiveDialogContent,
  ResponsiveDialogDescription,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
  ResponsiveDialogTrigger,
} from "@/components/ui/responsive-dialog";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";

export function SessionSearchDialog({ onSelect }: { onSelect?: () => void }) {
  const navigate = useNavigate();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");

  const trimmed = query.trim();
  const searchQuery = useQuery({
    queryKey: ["session-search", trimmed],
    queryFn: () => api.searchSessions(trimmed, 20),
    enabled: open && trimmed.length >= 2,
  });

  const hits = searchQuery.data ?? [];

  return (
    <ResponsiveDialog open={open} onOpenChange={setOpen}>
      <ResponsiveDialogTrigger
        render={
          <Button
            variant="ghost"
            size="icon-xs"
            title="Search past sessions"
            aria-label="Search past sessions"
          />
        }
      >
        <MagnifyingGlassIcon className="size-3.5" />
      </ResponsiveDialogTrigger>
      <ResponsiveDialogContent className="sm:max-w-lg">
        <ResponsiveDialogHeader>
          <ResponsiveDialogTitle>Search sessions</ResponsiveDialogTitle>
          <ResponsiveDialogDescription>
            Full-text search (SQLite FTS5) across all conversations in this profile.
          </ResponsiveDialogDescription>
        </ResponsiveDialogHeader>

        <ResponsiveDialogBody className="space-y-3 pb-[max(1rem,env(safe-area-inset-bottom))] md:pb-0">
          <Input
            autoFocus
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Type keywords (min 2 chars)..."
          />

          <div className="max-h-72 space-y-1.5 overflow-y-auto">
            {trimmed.length < 2 ? (
              <p className="py-4 text-center text-xs text-muted-foreground">
                Enter at least 2 characters to search history.
              </p>
            ) : searchQuery.isLoading ? (
              <p className="py-4 text-center text-xs text-muted-foreground">Searching...</p>
            ) : hits.length === 0 ? (
              <p className="py-4 text-center text-xs text-muted-foreground">No matches found.</p>
            ) : (
              hits.map((hit) => (
                <button
                  key={`${hit.session_id}-${hit.message_id}`}
                  type="button"
                  onClick={() => {
                    setOpen(false);
                    onSelect?.();
                    navigate({
                      to: "/sessions/$sessionId",
                      params: { sessionId: hit.session_id },
                    });
                  }}
                  className="flex w-full cursor-pointer flex-col gap-0.5 rounded-lg border border-border px-3 py-2 text-left transition-colors hover:bg-muted/60"
                >
                  <div className="flex items-center gap-1.5 text-xs font-medium">
                    <ChatCircleTextIcon className="size-3.5 shrink-0 text-primary" />
                    <span className="truncate">{hit.session_title}</span>
                  </div>
                  <p className="line-clamp-2 text-[11px] text-muted-foreground">{hit.snippet}</p>
                </button>
              ))
            )}
          </div>
        </ResponsiveDialogBody>
      </ResponsiveDialogContent>
    </ResponsiveDialog>
  );
}
