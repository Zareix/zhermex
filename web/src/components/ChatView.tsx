import {
  BrainIcon,
  CaretDownIcon,
  CaretRightIcon,
  PaperPlaneRightIcon,
  StopIcon,
  TrashIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { type FormEvent, type KeyboardEvent, useEffect, useRef, useState } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ApiClientError, type MessageRecord, api } from "@/lib/api";
import { useSessionStream } from "@/lib/stream";
import { cn } from "@/lib/utils";

function ThinkingBlock({ text, streaming = false }: { text: string; streaming?: boolean }) {
  const [open, setOpen] = useState(streaming);

  useEffect(() => {
    if (streaming) setOpen(true);
  }, [streaming]);

  return (
    <div className="mb-2 rounded-lg border border-border/70 bg-muted/40 text-xs">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        className="flex w-full items-center gap-1.5 px-3 py-1.5 text-left font-medium text-muted-foreground hover:text-foreground"
      >
        {open ? <CaretDownIcon className="size-3.5" /> : <CaretRightIcon className="size-3.5" />}
        <BrainIcon className={cn("size-3.5", streaming && "animate-pulse text-primary")} />
        <span>{streaming ? "Thinking..." : "Reasoning"}</span>
      </button>
      {open && (
        <div className="border-t border-border/50 px-3 py-2 font-mono text-[11px] leading-relaxed whitespace-pre-wrap text-muted-foreground">
          {text}
        </div>
      )}
    </div>
  );
}

function MarkdownBody({ content }: { content: string }) {
  return (
    <div className="prose-zhermex space-y-2.5 text-sm leading-relaxed break-words">
      <Markdown
        remarkPlugins={[remarkGfm]}
        components={{
          p: ({ children }) => <p className="leading-relaxed">{children}</p>,
          ul: ({ children }) => <ul className="list-disc space-y-1 pl-5">{children}</ul>,
          ol: ({ children }) => <ol className="list-decimal space-y-1 pl-5">{children}</ol>,
          h1: ({ children }) => <h1 className="text-base font-semibold">{children}</h1>,
          h2: ({ children }) => <h2 className="text-sm font-semibold">{children}</h2>,
          h3: ({ children }) => <h3 className="text-sm font-medium">{children}</h3>,
          a: ({ href, children }) => (
            <a
              href={href}
              target="_blank"
              rel="noreferrer"
              className="text-primary underline underline-offset-2 hover:opacity-80"
            >
              {children}
            </a>
          ),
          code: ({ className, children }) => {
            const isBlock = Boolean(className?.includes("language-"));
            if (isBlock) {
              return (
                <code className="block overflow-x-auto rounded-md border border-border bg-muted/70 p-3 font-mono text-xs leading-relaxed">
                  {children}
                </code>
              );
            }
            return (
              <code className="rounded bg-muted px-1.5 py-0.5 font-mono text-[0.85em]">
                {children}
              </code>
            );
          },
          pre: ({ children }) => <pre className="my-2 overflow-x-auto">{children}</pre>,
          blockquote: ({ children }) => (
            <blockquote className="border-l-2 border-primary/50 pl-3 text-muted-foreground italic">
              {children}
            </blockquote>
          ),
          table: ({ children }) => (
            <div className="overflow-x-auto">
              <table className="w-full border-collapse text-xs">{children}</table>
            </div>
          ),
          th: ({ children }) => (
            <th className="border border-border bg-muted/50 px-2.5 py-1.5 text-left font-medium">
              {children}
            </th>
          ),
          td: ({ children }) => <td className="border border-border px-2.5 py-1.5">{children}</td>,
        }}
      >
        {content}
      </Markdown>
    </div>
  );
}

function MessageBubble({ message }: { message: MessageRecord }) {
  const isUser = message.role === "user";
  const thinking = message.parts
    .filter((p) => p.type === "thinking")
    .map((p) => p.text)
    .join("\n");
  const text = message.parts
    .filter((p) => p.type === "text")
    .map((p) => p.text)
    .join("\n");

  if (isUser) {
    return (
      <div className="flex justify-end">
        <div className="max-w-[85%] rounded-2xl bg-primary px-4 py-2.5 text-sm leading-relaxed whitespace-pre-wrap text-primary-foreground sm:max-w-[75%]">
          {text}
        </div>
      </div>
    );
  }

  return (
    <div className="flex flex-col items-start">
      <div className="w-full max-w-3xl">
        {thinking && <ThinkingBlock text={thinking} />}
        {text && <MarkdownBody content={text} />}
        {message.usage && message.usage.total_tokens > 0 && (
          <p className="mt-1.5 font-mono text-[10px] text-muted-foreground/70">
            {message.usage.total_tokens} tokens ({message.usage.prompt_tokens} in /{" "}
            {message.usage.completion_tokens} out)
          </p>
        )}
      </div>
    </div>
  );
}

export function NewChatView() {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<string | null>(null);

  const startMutation = useMutation({
    mutationFn: async (prompt: string) => {
      const session = await api.createSession();
      await api.sendMessage(session.id, prompt);
      return session;
    },
    onSuccess: (session) => {
      setDraft("");
      setError(null);
      queryClient.invalidateQueries({ queryKey: ["sessions"] });
      navigate({ to: "/sessions/$sessionId", params: { sessionId: session.id } });
    },
    onError: (err) => {
      setError(err instanceof ApiClientError ? err.message : "Failed to start chat");
    },
  });

  const submit = () => {
    const trimmed = draft.trim();
    if (!trimmed || startMutation.isPending) return;
    startMutation.mutate(trimmed);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      submit();
    }
  };

  return (
    <div className="mx-auto flex h-full max-w-3xl flex-col justify-between">
      <div className="flex flex-1 flex-col items-center justify-center gap-3 px-4 text-center">
        <div className="flex size-11 items-center justify-center rounded-xl bg-primary/15 text-primary">
          <BrainIcon className="size-6" weight="duotone" />
        </div>
        <h1 className="text-xl font-semibold tracking-tight">Zhermex</h1>
        <p className="max-w-md text-sm text-muted-foreground">
          Ask anything. Runs execute asynchronously on the server — you can switch tabs or lose
          connection without interrupting the agent.
        </p>
      </div>

      <div className="shrink-0 pt-3">
        {error && (
          <div className="mb-2 flex items-center gap-2 rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive">
            <WarningCircleIcon className="size-4 shrink-0" />
            <span>{error}</span>
          </div>
        )}
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            submit();
          }}
          className="flex items-end gap-2 rounded-xl border border-input bg-card p-2 shadow-xs focus-within:border-ring focus-within:ring-2 focus-within:ring-ring/30"
        >
          <textarea
            rows={2}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={onKeyDown}
            placeholder="Message Zhermex..."
            className="max-h-40 min-h-[44px] flex-1 resize-none bg-transparent px-2 py-1.5 text-base outline-none placeholder:text-muted-foreground md:text-sm"
          />
          <Button
            type="submit"
            size="icon"
            disabled={!draft.trim() || startMutation.isPending}
            aria-label="Send message"
          >
            <PaperPlaneRightIcon className="size-4" weight="fill" />
          </Button>
        </form>
      </div>
    </div>
  );
}

export function SessionChatView({ sessionId }: { sessionId: string }) {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [draft, setDraft] = useState("");
  const [sendError, setSendError] = useState<string | null>(null);
  const bottomRef = useRef<HTMLDivElement | null>(null);

  const detailQuery = useQuery({
    queryKey: ["session", sessionId],
    queryFn: () => api.getSession(sessionId),
  });

  // Only start SSE after initial detail load so we know exact cursor & active_run
  const initialActiveRunId = detailQuery.data?.active_run?.id ?? null;
  const initialAfterSeq = initialActiveRunId ? 0 : (detailQuery.data?.latest_seq ?? 0);

  const stream = useSessionStream({
    sessionId,
    enabled: Boolean(detailQuery.data),
    initialAfterSeq,
    initialActiveRunId,
    onRunSettled: () => {
      queryClient.invalidateQueries({ queryKey: ["session", sessionId] });
      queryClient.invalidateQueries({ queryKey: ["sessions"] });
    },
  });

  const sendMutation = useMutation({
    mutationFn: (content: string) => api.sendMessage(sessionId, content),
    onSuccess: () => {
      setDraft("");
      setSendError(null);
      queryClient.invalidateQueries({ queryKey: ["session", sessionId] });
      queryClient.invalidateQueries({ queryKey: ["sessions"] });
    },
    onError: (err) => {
      setSendError(err instanceof ApiClientError ? err.message : "Failed to send message");
    },
  });

  const cancelMutation = useMutation({
    mutationFn: (runId: string) => api.cancelRun(runId),
  });

  const deleteMutation = useMutation({
    mutationFn: () => api.deleteSession(sessionId),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["sessions"] });
      navigate({ to: "/" });
    },
  });

  const messageCount = detailQuery.data?.messages.length ?? 0;
  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [messageCount, stream.text, stream.thinking, stream.isRunning]);

  if (detailQuery.isLoading) {
    return (
      <div className="flex h-full items-center justify-center text-sm text-muted-foreground">
        Loading session...
      </div>
    );
  }

  if (detailQuery.isError || !detailQuery.data) {
    return (
      <div className="mx-auto max-w-2xl py-8 text-center text-sm text-destructive">
        Session not found or failed to load.
      </div>
    );
  }

  const { session, messages } = detailQuery.data;
  const effectiveRunId = stream.activeRunId ?? detailQuery.data.active_run?.id ?? null;
  const isRunning = stream.isRunning || Boolean(detailQuery.data.active_run);
  const displayError = sendError ?? stream.error;

  const submit = () => {
    const trimmed = draft.trim();
    if (!trimmed || sendMutation.isPending || isRunning) return;
    sendMutation.mutate(trimmed);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      submit();
    }
  };

  return (
    <div className="mx-auto flex h-full max-w-3xl flex-col">
      {/* Session Header */}
      <div className="mb-3 flex shrink-0 items-center justify-between gap-2 border-b border-border pb-3">
        <div className="min-w-0">
          <h1 className="truncate text-base font-semibold tracking-tight">{session.title}</h1>
          <div className="mt-0.5 flex items-center gap-2 text-xs text-muted-foreground">
            {isRunning && (
              <span className="inline-flex items-center gap-1.5 text-primary">
                <span className="size-2 animate-pulse rounded-full bg-primary" />
                Running
              </span>
            )}
            {(stream.activeModel ?? session.model_override) && (
              <Badge variant="outline" className="font-mono text-[10px]">
                {stream.activeModel ?? session.model_override}
              </Badge>
            )}
          </div>
        </div>
        <Button
          variant="ghost"
          size="icon-sm"
          title="Delete session"
          aria-label="Delete session"
          disabled={deleteMutation.isPending}
          onClick={() => deleteMutation.mutate()}
        >
          <TrashIcon className="size-4 text-muted-foreground hover:text-destructive" />
        </Button>
      </div>

      {/* Messages */}
      <div className="min-h-0 flex-1 space-y-5 overflow-y-auto pr-1">
        {messages.length === 0 && !isRunning ? (
          <div className="py-12 text-center text-sm text-muted-foreground">
            Send a message to start this conversation.
          </div>
        ) : (
          messages.map((msg) => <MessageBubble key={msg.id} message={msg} />)
        )}

        {isRunning && (
          <div className="flex flex-col items-start">
            <div className="w-full max-w-3xl">
              {stream.thinking && <ThinkingBlock text={stream.thinking} streaming />}
              {stream.text ? (
                <MarkdownBody content={stream.text} />
              ) : (
                !stream.thinking && (
                  <div className="flex items-center gap-2 text-xs text-muted-foreground">
                    <span className="size-2 animate-pulse rounded-full bg-primary" />
                    <span>Thinking...</span>
                  </div>
                )
              )}
            </div>
          </div>
        )}

        <div ref={bottomRef} />
      </div>

      {/* Error + Composer */}
      <div className="shrink-0 pt-3">
        {displayError && (
          <div className="mb-2 flex items-start gap-2 rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive">
            <WarningCircleIcon className="mt-0.5 size-4 shrink-0" />
            <span className="break-words">{displayError}</span>
          </div>
        )}

        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            submit();
          }}
          className="flex items-end gap-2 rounded-xl border border-input bg-card p-2 shadow-xs focus-within:border-ring focus-within:ring-2 focus-within:ring-ring/30"
        >
          <textarea
            rows={1}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={onKeyDown}
            disabled={isRunning}
            placeholder={isRunning ? "Agent is running..." : "Message Zhermex..."}
            className="max-h-40 min-h-[38px] flex-1 resize-none bg-transparent px-2 py-1.5 text-base outline-none placeholder:text-muted-foreground disabled:opacity-60 md:text-sm"
          />
          {isRunning && effectiveRunId ? (
            <Button
              type="button"
              variant="destructive"
              size="icon"
              title="Stop generation"
              aria-label="Stop generation"
              disabled={cancelMutation.isPending}
              onClick={() => cancelMutation.mutate(effectiveRunId)}
            >
              <StopIcon className="size-4" weight="fill" />
            </Button>
          ) : (
            <Button
              type="submit"
              size="icon"
              disabled={!draft.trim() || sendMutation.isPending}
              aria-label="Send message"
            >
              <PaperPlaneRightIcon className="size-4" weight="fill" />
            </Button>
          )}
        </form>
      </div>
    </div>
  );
}
