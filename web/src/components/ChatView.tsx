import {
  ArrowUpIcon,
  BrainIcon,
  StopIcon,
  TrashIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { type FormEvent, type KeyboardEvent, useState } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Bubble, BubbleContent } from "@/components/ui/bubble";
import { Button } from "@/components/ui/button";
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty";
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupText,
  InputGroupTextarea,
} from "@/components/ui/input-group";
import { Message, MessageContent, MessageFooter } from "@/components/ui/message";
import {
  MessageScroller,
  MessageScrollerButton,
  MessageScrollerContent,
  MessageScrollerItem,
  MessageScrollerProvider,
  MessageScrollerViewport,
  useMessageScroller,
} from "@/components/ui/message-scroller";
import { Separator } from "@/components/ui/separator";
import { Skeleton } from "@/components/ui/skeleton";
import {
  Trace,
  TraceCollapsible,
  TraceCollapsibleContent,
  TraceCollapsibleTrigger,
  TraceIcon,
  TraceLine,
  TraceTitle,
} from "@/components/ui/trace";
import { ApiClientError, type MessageRecord, api } from "@/lib/api";
import { useSessionStream } from "@/lib/stream";

function ReasoningTrace({ text, streaming = false }: { text: string; streaming?: boolean }) {
  return (
    <Trace>
      <TraceCollapsible defaultOpen={false}>
        <TraceCollapsibleTrigger>
          <TraceLine status={streaming ? "running" : undefined}>
            <TraceIcon>
              <BrainIcon weight="duotone" />
            </TraceIcon>
            <TraceTitle>{streaming ? "Thinking" : "Thought"}</TraceTitle>
          </TraceLine>
        </TraceCollapsibleTrigger>
        <TraceCollapsibleContent className="font-mono text-xs whitespace-pre-wrap">
          {text}
        </TraceCollapsibleContent>
      </TraceCollapsible>
    </Trace>
  );
}

function MarkdownBody({ content }: { content: string }) {
  return (
    <div className="space-y-2.5 text-sm leading-relaxed break-words">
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
                <code className="block overflow-x-auto rounded-lg border border-border bg-muted/70 p-3 font-mono text-xs leading-relaxed">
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

function MessageRow({ message }: { message: MessageRecord }) {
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
      <MessageScrollerItem messageId={message.id} scrollAnchor>
        <Message align="end">
          <MessageContent>
            <Bubble align="end" variant="default">
              <BubbleContent className="whitespace-pre-wrap">{text}</BubbleContent>
            </Bubble>
          </MessageContent>
        </Message>
      </MessageScrollerItem>
    );
  }

  return (
    <MessageScrollerItem messageId={message.id}>
      <Message align="start">
        <MessageContent>
          {thinking && <ReasoningTrace text={thinking} />}
          {text && (
            <Bubble variant="ghost">
              <BubbleContent className="w-full">
                <MarkdownBody content={text} />
              </BubbleContent>
            </Bubble>
          )}
          {message.usage && message.usage.total_tokens > 0 && (
            <MessageFooter className="font-mono text-[10px] text-muted-foreground/70">
              {message.usage.total_tokens} tokens ({message.usage.prompt_tokens} in /{" "}
              {message.usage.completion_tokens} out)
            </MessageFooter>
          )}
        </MessageContent>
      </Message>
    </MessageScrollerItem>
  );
}

interface PromptComposerProps {
  value: string;
  onChange: (value: string) => void;
  onSubmit: () => void;
  onStop?: () => void;
  isRunning?: boolean;
  isSubmitting?: boolean;
  error?: string | null;
  placeholder?: string;
}

function PromptComposer({
  value,
  onChange,
  onSubmit,
  onStop,
  isRunning = false,
  isSubmitting = false,
  error,
  placeholder = "Message Zhermex...",
}: PromptComposerProps) {
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      onSubmit();
    }
  };

  return (
    <div className="shrink-0 px-4 pt-2 pb-[max(1rem,env(safe-area-inset-bottom))] md:px-6 md:pb-5">
      <div className="mx-auto w-full max-w-3xl">
        {error && (
          <Alert variant="destructive" className="mb-2.5">
            <WarningCircleIcon className="size-4" />
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        )}
        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            onSubmit();
          }}
        >
          <InputGroup className="bg-card shadow-xs">
            <InputGroupTextarea
              value={value}
              onChange={(e) => onChange(e.target.value)}
              onKeyDown={onKeyDown}
              disabled={isRunning}
              placeholder={isRunning ? "Agent is running..." : placeholder}
              className="max-h-40 min-h-12 px-3 pt-2.5 pb-1"
            />
            <InputGroupAddon align="block-end" className="justify-between pt-1 pb-2">
              <InputGroupText className="text-[11px]">
                Enter to send · Shift+Enter for newline
              </InputGroupText>
              {isRunning && onStop ? (
                <InputGroupButton
                  type="button"
                  variant="destructive"
                  size="icon-sm"
                  className="rounded-full"
                  title="Stop generation"
                  aria-label="Stop generation"
                  onClick={onStop}
                >
                  <StopIcon className="size-4" weight="fill" />
                </InputGroupButton>
              ) : (
                <InputGroupButton
                  type="submit"
                  variant="default"
                  size="icon-sm"
                  className="rounded-full"
                  disabled={!value.trim() || isSubmitting}
                  aria-label="Send message"
                >
                  <ArrowUpIcon className="size-4" weight="bold" />
                </InputGroupButton>
              )}
            </InputGroupAddon>
          </InputGroup>
        </form>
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

  return (
    <div className="flex h-full min-h-0 flex-1 flex-col justify-between overflow-hidden">
      <div className="flex min-h-0 flex-1 items-center justify-center px-4">
        <Empty className="border-0">
          <EmptyHeader>
            <EmptyMedia variant="icon" className="size-12 rounded-xl bg-primary/15 text-primary">
              <BrainIcon className="size-6" weight="duotone" />
            </EmptyMedia>
            <EmptyTitle className="text-lg">Zhermex</EmptyTitle>
            <EmptyDescription>
              Ask anything. Runs execute asynchronously on the server — you can switch tabs or lose
              connection without interrupting the agent.
            </EmptyDescription>
          </EmptyHeader>
        </Empty>
      </div>

      <PromptComposer
        value={draft}
        onChange={setDraft}
        onSubmit={submit}
        isSubmitting={startMutation.isPending}
        error={error}
      />
    </div>
  );
}

function SessionChatInner({ sessionId }: { sessionId: string }) {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const { scrollToEnd } = useMessageScroller();
  const [draft, setDraft] = useState("");
  const [sendError, setSendError] = useState<string | null>(null);

  const detailQuery = useQuery({
    queryKey: ["session", sessionId],
    queryFn: () => api.getSession(sessionId),
  });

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
      requestAnimationFrame(() => scrollToEnd({ behavior: "smooth" }));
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

  if (detailQuery.isLoading) {
    return (
      <div className="mx-auto flex h-full w-full max-w-3xl flex-col gap-4 p-4 md:p-6">
        <Skeleton className="h-6 w-48" />
        <Separator />
        <Skeleton className="ml-auto h-10 w-56 rounded-2xl" />
        <Skeleton className="h-24 w-full rounded-xl" />
      </div>
    );
  }

  if (detailQuery.isError || !detailQuery.data) {
    return (
      <div className="mx-auto w-full max-w-2xl p-4 py-8 md:p-6">
        <Alert variant="destructive">
          <WarningCircleIcon className="size-4" />
          <AlertDescription>Session not found or failed to load.</AlertDescription>
        </Alert>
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

  return (
    <div className="flex h-full min-h-0 flex-1 flex-col overflow-hidden">
      {/* Session Header */}
      <div className="shrink-0 px-4 pt-3 md:px-6 md:pt-4">
        <div className="mx-auto flex w-full max-w-3xl items-center justify-between gap-2 pb-3">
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
        <Separator className="mx-auto max-w-3xl" />
      </div>

      {/* Messages via official shadcn AI Elements MessageScroller */}
      <MessageScroller className="min-h-0 flex-1">
        <MessageScrollerViewport aria-label="Chat messages" className="px-4 md:px-6">
          <MessageScrollerContent className="mx-auto w-full max-w-3xl py-4 pb-8">
            {messages.length === 0 && !isRunning ? (
              <Empty className="border-0 py-12">
                <EmptyDescription>Send a message to start this conversation.</EmptyDescription>
              </Empty>
            ) : (
              messages.map((msg) => <MessageRow key={msg.id} message={msg} />)
            )}

            {isRunning && (
              <MessageScrollerItem
                messageId={effectiveRunId ? `streaming-${effectiveRunId}` : "streaming"}
              >
                <Message align="start">
                  <MessageContent>
                    {stream.thinking ? (
                      <ReasoningTrace text={stream.thinking} streaming />
                    ) : (
                      !stream.text && (
                        <Trace>
                          <TraceLine status="running">
                            <TraceIcon>
                              <BrainIcon weight="duotone" />
                            </TraceIcon>
                            <TraceTitle>Thinking</TraceTitle>
                          </TraceLine>
                        </Trace>
                      )
                    )}
                    {stream.text && (
                      <Bubble variant="ghost">
                        <BubbleContent className="w-full">
                          <MarkdownBody content={stream.text} />
                        </BubbleContent>
                      </Bubble>
                    )}
                  </MessageContent>
                </Message>
              </MessageScrollerItem>
            )}
          </MessageScrollerContent>
        </MessageScrollerViewport>
        <MessageScrollerButton
          direction="end"
          behavior="smooth"
          className="rounded-full shadow-md"
        />
      </MessageScroller>

      {/* Error + Composer */}
      <PromptComposer
        value={draft}
        onChange={setDraft}
        onSubmit={submit}
        onStop={effectiveRunId ? () => cancelMutation.mutate(effectiveRunId) : undefined}
        isRunning={isRunning}
        isSubmitting={sendMutation.isPending}
        error={displayError}
      />
    </div>
  );
}

export function SessionChatView({ sessionId }: { sessionId: string }) {
  return (
    <MessageScrollerProvider autoScroll defaultScrollPosition="end">
      <SessionChatInner sessionId={sessionId} />
    </MessageScrollerProvider>
  );
}
