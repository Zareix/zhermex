import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { BotAvatarView } from "app-botavatar";
import { SelectableText } from "app-selectabletext";
import { ThinkingOrbView } from "app-thinkingorb";
import { isLiquidGlassSupported, LiquidGlassView } from "nitro-ui-glass";
import { useNavigation, type StackNavigationProp } from "nitro-ui-navigation";
import {
  createListDataSource,
  Image,
  Keyboard,
  List,
  LongPressGestureRecognizer,
  TapGestureRecognizer,
  Text,
  TextInput,
  useKeyboardInset,
  useSafeAreaInsets,
  View,
  type ListItem,
  type ListRenderers,
} from "nitro-ui-renderer";
import type { TextInput as NativeTextInput } from "nitro-ui-renderer/hybrids";
import { formatNetworkError, zhermexApi } from "../api/client";
import { useSessionStream } from "../api/stream";
import type {
  ContentPart,
  LiveToolCall,
  MessageRecord,
  QueuedMessageRecord,
  RunRecord,
  SessionRecord,
} from "../api/types";
import arrowUpIcon from "../assets/icons/arrow-up.svg";
import stopIcon from "../assets/icons/stop.svg";
import { CollapsibleBlock } from "../components/CollapsibleBlock";
import { GlassButton } from "../components/GlassButton";
import { MarkdownView } from "../components/MarkdownView";
import { ToolIcon } from "../components/ToolIcon";
import { useAuth } from "../context/AuthContext";
import { chatBridge } from "../lib/chatBridge";
import { formatElapsedSince, turnDurationLabelsByMessage } from "../lib/duration";
import { orbStateForTool, profileAvatarOf } from "../lib/profileAvatar";
import {
  collectCommittedToolCallIds,
  filterUncommittedLiveToolCalls,
  formatToolBody,
  resolveCommittedToolCall,
  summarizeToolCall,
  type ResolvedToolCall,
  type ToolResultEntry,
} from "../lib/tools";
import type { ChatStackParamList } from "../navigation/types";
import { settingsStorage } from "../storage";
import { useTheme } from "../theme";

interface ChatScreenProps {
  route: {
    params?: ChatStackParamList["Chat"];
  };
}

type ChatRowTypes = {
  summary: { summary: string; open: boolean };
  user: { id: string; text: string };
  assistant: {
    id: string;
    thinking: string[];
    toolCalls: ResolvedToolCall[];
    text: string;
    expandedKey: string;
    durationLabel?: string;
  };
  live: {
    isRunning: boolean;
    activeModel: string | null;
    thinking: string;
    toolCalls: LiveToolCall[];
    text: string;
    expandedKey: string;
    elapsedLabel?: string;
  };
  error: { message: string };
  empty: { title: string; subtitle: string };
  anchor: { epoch: number };
};

/** Plain text preview of a queued message's first text part. */
function queuedPreview(q: QueuedMessageRecord): string {
  return (
    q.parts
      .filter((p): p is Extract<ContentPart, { type: "text" }> => p.type === "text")
      .map((p) => p.text)
      .join(" ")
      .trim() || "(attachment)"
  );
}

function createChatSource() {  return createListDataSource<ChatRowTypes>({
    isContentEqualByType: {
      summary: (a, b) => a.data.summary === b.data.summary && a.data.open === b.data.open,
      user: (a, b) => a.data.id === b.data.id && a.data.text === b.data.text,
      assistant: (a, b) =>
        a.data.id === b.data.id &&
        a.data.text === b.data.text &&
        a.data.durationLabel === b.data.durationLabel &&
        a.data.expandedKey === b.data.expandedKey &&
        a.data.thinking.length === b.data.thinking.length &&
        a.data.thinking.every((t, idx) => t === b.data.thinking[idx]) &&
        a.data.toolCalls.length === b.data.toolCalls.length &&
        a.data.toolCalls.every(
          (call, idx) =>
            call.id === b.data.toolCalls[idx]?.id &&
            call.status === b.data.toolCalls[idx]?.status &&
            call.output === b.data.toolCalls[idx]?.output,
        ),
      live: (a, b) =>
        a.data.isRunning === b.data.isRunning &&
        a.data.activeModel === b.data.activeModel &&
        a.data.elapsedLabel === b.data.elapsedLabel &&
        a.data.thinking === b.data.thinking &&
        a.data.text === b.data.text &&
        a.data.expandedKey === b.data.expandedKey &&
        a.data.toolCalls.length === b.data.toolCalls.length &&
        a.data.toolCalls.every(
          (t, idx) =>
            t.id === b.data.toolCalls[idx]?.id &&
            t.status === b.data.toolCalls[idx]?.status &&
            t.output === b.data.toolCalls[idx]?.output,
        ),
      error: (a, b) => a.data.message === b.data.message,
      empty: (a, b) => a.data.title === b.data.title && a.data.subtitle === b.data.subtitle,
      anchor: (a, b) => a.data.epoch === b.data.epoch,
    },
  });
}

export function ChatScreen({ route }: ChatScreenProps) {
  const insets = useSafeAreaInsets();
  const keyboardInset = useKeyboardInset();
  const { colors } = useTheme();
  const navigation = useNavigation<StackNavigationProp<ChatStackParamList>>();
  const { activeProfile, profileVersion } = useAuth();

  const [dataSource] = useState(createChatSource);
  const [sessionId, setSessionId] = useState<string | undefined>(route.params?.sessionId);
  const [session, setSession] = useState<SessionRecord | null>(null);
  const [defaultModelLabel, setDefaultModelLabel] = useState<string>("Default model");
  const [pendingModelOverride, setPendingModelOverride] = useState<string | null>(
    () => route.params?.modelOverride ?? null,
  );
  const [messages, setMessages] = useState<MessageRecord[]>([]);
  const [runs, setRuns] = useState<RunRecord[]>([]);
  const [queue, setQueue] = useState<QueuedMessageRecord[]>([]);
  const [initialAfterSeq, setInitialAfterSeq] = useState(0);
  const [initialActiveRunId, setInitialActiveRunId] = useState<string | null>(null);
  const [initialRunStartedAt, setInitialRunStartedAt] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const [loading, setLoading] = useState(() => Boolean(route.params?.sessionId));
  const [sending, setSending] = useState(false);
  const [draft, setDraft] = useState(() =>
    !route.params?.sessionId && !route.params?.autoSend ? (route.params?.initialPrompt ?? "") : "",
  );
  const [error, setError] = useState<string | null>(null);
  const [anchorEpoch, setAnchorEpoch] = useState(1);
  // Auto-follow state: false while the user scrolled away from the live bottom.
  const [following, setFollowing] = useState(true);
  const [expandedBlocks, setExpandedBlocks] = useState<Record<string, boolean>>({});

  const inputRef = useRef<NativeTextInput | null>(null);
  const followTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const handledNonceRef = useRef<string | undefined>(undefined);
  const handleSendRef = useRef<(() => void) | null>(null);
  const handleQueueRef = useRef<(() => void) | null>(null);
  // Render-fresh "is a run active" flag, read from sendText without being in
  // its dependency list.
  const runningRef = useRef(false);
  const expandedRef = useRef(expandedBlocks);
  expandedRef.current = expandedBlocks;
  const keyboardOpenRef = useRef(keyboardInset > 0);
  keyboardOpenRef.current = keyboardInset > 0;

  const dismissKeyboardTap = useMemo(() => {
    const tap = new TapGestureRecognizer();
    tap.gestureRecognizerShouldBegin = () => keyboardOpenRef.current;
    tap.onTap = () => {
      void Keyboard.dismiss();
    };
    return [tap];
  }, []);

  const toggleBlock = useCallback((blockId: string) => {
    setExpandedBlocks((prev) => ({
      ...prev,
      [blockId]: !prev[blockId],
    }));
  }, []);

  // Bottom tracking from the native list (issue #34): leaving the bottom pauses
  // follow; returning re-arms the anchor silently. Debounced so keyboard or
  // layout transients never flip the state (they made the button blink).
  const handleBottomChange = useCallback((atBottom: boolean) => {
    if (followTimerRef.current !== null) clearTimeout(followTimerRef.current);
    followTimerRef.current = setTimeout(() => {
      followTimerRef.current = null;
      setFollowing(atBottom);
      if (atBottom) setAnchorEpoch((e) => e + 1);
    }, 200);
  }, []);

  const resumeFollow = useCallback(() => {
    setFollowing(true);
    setAnchorEpoch((e) => e + 1);
  }, []);

  const resumeTap = useMemo(() => {
    const tap = new TapGestureRecognizer();
    tap.onTap = resumeFollow;
    return [tap];
  }, [resumeFollow]);

  const loadDefaultModel = useCallback(() => {
    void zhermexApi
      .getConfig()
      .then((cfg) => {
        setDefaultModelLabel(cfg.profile.model.name);
      })
      .catch(() => {
        // Non-fatal
      });
  }, []);

  const fetchQueue = useCallback(() => {
    if (!sessionId) return;
    void zhermexApi
      .getSessionQueue(sessionId)
      .then(setQueue)
      .catch(() => {
        // Non-fatal
      });
  }, [sessionId]);

  useEffect(() => {
    loadDefaultModel();
  }, [loadDefaultModel]);

  // The open session lives in the previous profile's database: reset to a new
  // chat when the profile changes so the stream and history are re-fetched.
  const profileVersionRef = useRef(profileVersion);
  useEffect(() => {
    if (profileVersionRef.current === profileVersion) return;
    profileVersionRef.current = profileVersion;
    setSessionId(undefined);
    setSession(null);
    setMessages([]);
    setRuns([]);
    setQueue([]);
    setExpandedBlocks({});
    setError(null);
    setInitialAfterSeq(0);
    setInitialActiveRunId(null);
    setInitialRunStartedAt(null);
    setPendingModelOverride(null);
    setLoading(false);
    setFollowing(true);
    setDraft("");
    inputRef.current?.setText("");
    navigation.setOptions({ title: "New chat" });
    loadDefaultModel();
  }, [loadDefaultModel, navigation, profileVersion]);

  useEffect(() => {
    return chatBridge.subscribeModelPicked((model) => {
      setPendingModelOverride(model);
      setSession((prev) => (prev ? { ...prev, model_override: model } : prev));
    });
  }, []);

  useEffect(() => {
    return chatBridge.subscribeSendChoice((choice) => {
      if (choice === "steer") {
        void handleSendRef.current?.();
      } else {
        void handleQueueRef.current?.();
      }
    });
  }, []);

  const loadSessionDetail = useCallback(
    async (id: string, bumpAnchor = false) => {
      try {
        fetchQueue();
        const detail = await zhermexApi.getSession(id);
        setSession(detail.session);
        setPendingModelOverride(detail.session.model_override);
        setMessages(detail.messages);
        setRuns(detail.runs ?? []);
        settingsStorage.setSessionLastSeq(id, detail.latest_seq);
        setInitialAfterSeq(detail.latest_seq);
        setInitialActiveRunId(detail.active_run?.id ?? null);
        setInitialRunStartedAt(detail.active_run?.started_at ?? null);
        if (detail.session.title) {
          navigation.setOptions({ title: detail.session.title });
        }
        if (bumpAnchor) {
          setAnchorEpoch((e) => e + 1);
          setFollowing(true);
        }
        setError(null);
      } catch (err) {
        setError(formatNetworkError(err));
      } finally {
        setLoading(false);
      }
    },
    [fetchQueue, navigation],
  );

  useEffect(() => {
    if (sessionId) {
      void loadSessionDetail(sessionId, true);
    } else {
      setLoading(false);
    }
  }, [loadSessionDetail, sessionId]);

  useEffect(() => {
    const unsubscribe = navigation.addListener("focus", () => {
      loadDefaultModel();
      if (sessionId) {
        void loadSessionDetail(sessionId, false);
      }
    });
    return unsubscribe;
  }, [loadDefaultModel, loadSessionDetail, navigation, sessionId]);

  const refreshMessages = useCallback(() => {
    if (!sessionId) return;
    fetchQueue();
    void zhermexApi
      .getSession(sessionId)
      .then((detail) => {
        setSession(detail.session);
        setPendingModelOverride(detail.session.model_override);
        setMessages(detail.messages);
        setRuns(detail.runs ?? []);
        if (detail.session.title) {
          navigation.setOptions({ title: detail.session.title });
        }
      })
      .catch(() => {
        // Keep current messages on transient refresh failure
      });
  }, [fetchQueue, navigation, sessionId]);

  const stream = useSessionStream({
    sessionId,
    enabled: Boolean(sessionId),
    initialAfterSeq,
    initialActiveRunId,
    initialRunStartedAt,
    onMessageCommitted: refreshMessages,
    onQueueChanged: fetchQueue,
    onSessionUpdated: (ev) => {
      if (ev.target_session_id === sessionId) {
        if (ev.title) {
          navigation.setOptions({ title: ev.title });
        }
        setSession((prev) =>
          prev
            ? {
                ...prev,
                title: ev.title ?? prev.title,
                model_override:
                  ev.model_override !== undefined ? ev.model_override : prev.model_override,
              }
            : prev,
        );
      }
    },
    onSessionDeleted: (ev) => {
      if (ev.target_session_id === sessionId) {
        navigation.goBack();
      }
    },
    onRunSettled: refreshMessages,
  });

  const toolResults = useMemo(() => {
    const map = new Map<string, ToolResultEntry>();
    for (const msg of messages) {
      if (msg.role !== "tool") continue;
      for (const part of msg.parts) {
        if (part.type === "tool_result") {
          map.set(part.tool_call_id, {
            content: part.content,
            is_error: part.is_error,
          });
        }
      }
    }
    return map;
  }, [messages]);

  const committedToolCallIds = useMemo(() => collectCommittedToolCallIds(messages), [messages]);

  const liveToolsById = useMemo(() => {
    const map = new Map<string, LiveToolCall>();
    for (const tc of stream.toolCalls) {
      map.set(tc.id, tc);
    }
    return map;
  }, [stream.toolCalls]);

  // Avoid duplicating tool calls already persisted in messages during live multi-turn streaming
  const liveUncommittedTools = useMemo(
    () => filterUncommittedLiveToolCalls(stream.toolCalls, committedToolCallIds),
    [stream.toolCalls, committedToolCallIds],
  );

  const showLiveAssistant =
    stream.isRunning ||
    stream.thinking.length > 0 ||
    liveUncommittedTools.length > 0 ||
    stream.text.length > 0;

  // Pristine new chat: greet like the web empty state (avatar + brand + tagline)
  // instead of a chat list. Any content, loading or error falls back to the list.
  const showGreeting =
    !sessionId && !loading && messages.length === 0 && !showLiveAssistant && !(error ?? stream.error);
  const greetingAvatar = showGreeting ? profileAvatarOf(activeProfile) : undefined;

  // Live turn timer: one tick per second while a run is active.
  useEffect(() => {
    if (!stream.isRunning) return;
    setNow(Date.now());
    const interval = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(interval);
  }, [stream.isRunning]);

  const durationLabels = useMemo(
    () =>
      turnDurationLabelsByMessage(
        runs,
        messages,
        stream.isRunning ? (stream.activeRunId ?? initialActiveRunId) : null,
        stream.lastCompletion,
      ),
    [
      runs,
      messages,
      stream.activeRunId,
      stream.isRunning,
      initialActiveRunId,
      stream.lastCompletion,
    ],
  );

  const liveElapsedLabel = useMemo(() => {
    if (!stream.isRunning) return undefined;
    const startedAt = stream.runStartedAt ?? initialRunStartedAt;
    if (!startedAt) return undefined;
    const parsed = Date.parse(startedAt);
    return formatElapsedSince(Number.isNaN(parsed) ? now : parsed, now);
  }, [stream.isRunning, stream.runStartedAt, initialRunStartedAt, now]);

  // Committed rows only change when messages or committed output change, not on
  // every streamed token; rebuilding them per delta was O(messages) per token.
  const committedRows = useMemo<ListItem<ChatRowTypes>[]>(() => {
    const rows: ListItem<ChatRowTypes>[] = [];

    if (session?.summary) {
      rows.push({
        type: "summary",
        key: "session-summary",
        data: {
          summary: session.summary,
          open: Boolean(expandedBlocks["session-summary"]),
        },
      });
    }

    if (loading) {
      rows.push({
        type: "empty",
        key: "loading",
        data: {
          title: "Loading conversation…",
          subtitle: "Syncing messages from Zhermex.",
        },
      });
    } else if (messages.length === 0 && !showLiveAssistant) {
      rows.push({
        type: "empty",
        key: "empty",
        data: sessionId
          ? // Existing empty session: same line as the web chat view.
            { title: "", subtitle: "Send a message to start this conversation." }
          : { title: "New conversation", subtitle: "Ask anything — detached agent runs stream live over SSE." },
      });
    } else {
      for (const msg of messages) {
        if (msg.role === "tool" || msg.role === "system") continue;

        if (msg.role === "user") {
          const text = msg.parts
            .filter((p): p is Extract<ContentPart, { type: "text" }> => p.type === "text")
            .map((p) => p.text)
            .join("\n")
            .trim();
          rows.push({
            type: "user",
            key: `u-${msg.id}`,
            data: { id: msg.id, text: text || "(attachment)" },
          });
          continue;
        }

        const thinking = msg.parts
          .filter((p): p is Extract<ContentPart, { type: "thinking" }> => p.type === "thinking")
          .map((p) => p.text);
        const toolCalls = msg.parts
          .filter((p): p is Extract<ContentPart, { type: "tool_call" }> => p.type === "tool_call")
          .map((call) => resolveCommittedToolCall(call, toolResults, liveToolsById));
        const text = msg.parts
          .filter((p): p is Extract<ContentPart, { type: "text" }> => p.type === "text")
          .map((p) => p.text)
          .join("\n")
          .trim();

        if (thinking.length === 0 && toolCalls.length === 0 && text.length === 0) continue;

        const keysForRow: string[] = [];
        thinking.forEach((_, idx) => {
          const k = `thinking-${msg.id}-${idx}`;
          if (expandedBlocks[k]) keysForRow.push(k);
        });
        toolCalls.forEach((c) => {
          const k = `tool-${c.id}`;
          if (expandedBlocks[k]) keysForRow.push(k);
        });

        rows.push({
          type: "assistant",
          key: `a-${msg.id}`,
          data: {
            id: msg.id,
            thinking,
            toolCalls,
            text,
            expandedKey: keysForRow.join(","),
            durationLabel: durationLabels.get(msg.id),
          },
        });
      }
    }

    return rows;
  }, [
    durationLabels,
    expandedBlocks,
    liveToolsById,
    loading,
    messages,
    session?.summary,
    session?.title,
    showLiveAssistant,
    toolResults,
  ]);

  useEffect(() => {
    const rows = [...committedRows];

    if (showLiveAssistant) {
      const liveKeys: string[] = [];
      if (expandedBlocks["live-thinking"]) liveKeys.push("live-thinking");
      for (const tc of liveUncommittedTools) {
        const k = `tool-${tc.id}`;
        if (expandedBlocks[k]) liveKeys.push(k);
      }
      rows.push({
        type: "live",
        key: "live-assistant",
        data: {
          isRunning: stream.isRunning,
          activeModel: stream.activeModel,
          thinking: stream.thinking,
          toolCalls: liveUncommittedTools,
          text: stream.text,
          expandedKey: liveKeys.join(","),
          elapsedLabel: liveElapsedLabel,
        },
      });
    }

    const activeError = error ?? stream.error;
    if (activeError) {
      rows.push({
        type: "error",
        key: "chat-error",
        data: { message: activeError },
      });
    }

    rows.push({
      type: "anchor",
      key: `bottom-${anchorEpoch}`,
      data: { epoch: anchorEpoch },
    });

    dataSource.replaceData(rows);
  }, [
    anchorEpoch,
    committedRows,
    dataSource,
    error,
    expandedBlocks,
    liveElapsedLabel,
    liveUncommittedTools,
    showLiveAssistant,
    stream.activeModel,
    stream.error,
    stream.isRunning,
    stream.text,
    stream.thinking,
  ]);

  const sendText = useCallback(
    async (
      rawText: string,
      override?: { targetSessionId?: string; modelOverride?: string | null },
    ) => {
      const text = rawText.trim();
      if (text.length === 0 || sending) return;

      setSending(true);
      setError(null);
      setDraft("");
      inputRef.current?.setText("");
      await Keyboard.dismiss();

      // Tracked so a failed send/steer does not leave a phantom user bubble.
      let optimisticId: string | null = null;
      try {
        let targetSessionId =
          override !== undefined && "targetSessionId" in override
            ? override.targetSessionId
            : sessionId;
        const resolvedModel =
          override !== undefined && "modelOverride" in override
            ? override.modelOverride
            : pendingModelOverride;

        if (!targetSessionId) {
          const created = await zhermexApi.createSession(undefined, resolvedModel ?? undefined);
          targetSessionId = created.id;
          setSession(created);
          setSessionId(created.id);
          navigation.setOptions({ title: created.title || "Chat" });
        }

        const optimisticMessage: MessageRecord = {
          id: `optimistic-${Date.now()}`,
          session_id: targetSessionId,
          run_id: null,
          role: "user",
          parts: [{ type: "text", text }],
          usage: null,
          created_at: new Date().toISOString(),
        };
        optimisticId = optimisticMessage.id;
        setMessages((prev) => [...prev, optimisticMessage]);
        setAnchorEpoch((e) => e + 1);
        setFollowing(true);

        if (runningRef.current && targetSessionId) {
          // Steer the active run instead of failing with 409 (issue #16).
          await zhermexApi.steerSession(targetSessionId, text);
          return;
        }

        const sent = await zhermexApi.sendMessage(targetSessionId, text);
        setInitialActiveRunId(sent.run_id);
      } catch (err) {
        if (optimisticId !== null) {
          const failedId = optimisticId;
          setMessages((prev) => prev.filter((msg) => msg.id !== failedId));
        }
        setError(formatNetworkError(err));
        setDraft(text);
        inputRef.current?.setText(text);
      } finally {
        setSending(false);
      }
    },
    [navigation, pendingModelOverride, sending, sessionId],
  );

  const handleSend = useCallback(async () => {
    await sendText(draft);
  }, [draft, sendText]);

  // Queue the draft for after the current run (issue #17).
  const handleQueue = useCallback(async () => {
    const text = draft.trim();
    if (text.length === 0 || !sessionId) return;
    setDraft("");
    inputRef.current?.setText("");
    await Keyboard.dismiss();
    try {
      await zhermexApi.sendMessage(sessionId, text, { queue: true });
      fetchQueue();
    } catch (err) {
      setError(formatNetworkError(err));
      setDraft(text);
      inputRef.current?.setText(text);
    }
  }, [draft, fetchQueue, sessionId]);

  const removeQueued = useCallback(
    async (messageId: string) => {
      if (!sessionId) return;
      try {
        await zhermexApi.deleteQueuedMessage(sessionId, messageId);
        fetchQueue();
      } catch (err) {
        setError(formatNetworkError(err));
      }
    },
    [fetchQueue, sessionId],
  );

  const sendQueued = useCallback(async () => {
    if (!sessionId) return;
    try {
      await zhermexApi.drainSessionQueue(sessionId);
      fetchQueue();
    } catch (err) {
      setError(formatNetworkError(err));
    }
  }, [fetchQueue, sessionId]);

  handleSendRef.current = () => {
    void handleSend();
  };
  handleQueueRef.current = () => {
    void handleQueue();
  };
  runningRef.current = Boolean(stream.isRunning && stream.activeRunId);

  useEffect(() => {
    const nonce = route.params?.nonce;
    if (!nonce || handledNonceRef.current === nonce) return;
    handledNonceRef.current = nonce;

    const nextSessionId = route.params?.sessionId;
    const nextModel = route.params?.modelOverride ?? null;
    const nextPrompt = route.params?.initialPrompt?.trim() ?? "";
    const shouldAutoSend = Boolean(route.params?.autoSend);

    if (nextSessionId && nextSessionId === sessionId) {
      void loadSessionDetail(nextSessionId, true);
      return;
    }

    setSessionId(nextSessionId);
    setSession(null);
    setMessages([]);
    setRuns([]);
    setExpandedBlocks({});
    setError(null);
    setInitialAfterSeq(0);
    setInitialActiveRunId(null);
    setInitialRunStartedAt(null);
    setPendingModelOverride(nextModel);
    setLoading(Boolean(nextSessionId));
    navigation.setOptions({
      title: route.params?.title || (nextSessionId ? "Chat" : "New chat"),
    });

    if (!nextSessionId && nextPrompt.length > 0) {
      if (shouldAutoSend) {
        setDraft("");
        inputRef.current?.setText("");
        void sendText(nextPrompt, { targetSessionId: undefined, modelOverride: nextModel });
      } else {
        setDraft(nextPrompt);
        inputRef.current?.setText(nextPrompt);
      }
    } else {
      setDraft("");
      inputRef.current?.setText("");
    }
  }, [
    loadSessionDetail,
    navigation,
    route.params?.autoSend,
    route.params?.initialPrompt,
    route.params?.modelOverride,
    route.params?.nonce,
    route.params?.sessionId,
    route.params?.title,
    sendText,
    sessionId,
  ]);

  const handleCancel = useCallback(async () => {
    const runId = stream.activeRunId;
    if (!runId) return;
    try {
      await zhermexApi.cancelRun(runId);
    } catch (err) {
      setError(formatNetworkError(err));
    }
  }, [stream.activeRunId]);

  const activeModel = session?.model_override ?? pendingModelOverride;
  const isRunningRun = Boolean(stream.isRunning && stream.activeRunId);
  const canSend = !sending && draft.trim().length > 0;
  // While a run is active: empty input shows the stop button; typing switches
  // back to the classic send button, which steers (tap) / queues (long-press).
  const stopMode = isRunningRun && draft.trim().length === 0;

  const modelChipTap = useMemo(() => {
    const tap = new TapGestureRecognizer();
    tap.onTap = () => {
      void Keyboard.dismiss();
      navigation.push("ModelPicker", {
        sessionId,
        currentModel: activeModel,
      });
    };
    return [tap];
  }, [activeModel, navigation, sessionId]);

  const profileChipTap = useMemo(() => {
    const tap = new TapGestureRecognizer();
    tap.onTap = () => {
      void Keyboard.dismiss();
      navigation.push("ProfileSwitcher");
    };
    return [tap];
  }, [navigation]);

  const queueChipGestures = useMemo(() => {
    const map = new Map<string, TapGestureRecognizer[]>();
    for (const q of queue) {
      const tap = new TapGestureRecognizer();
      tap.onTap = () => {
        void removeQueued(q.id);
      };
      map.set(q.id, [tap]);
    }
    return map;
  }, [queue, removeQueued]);

  const actionButtonTap = useMemo(() => {
    const tap = new TapGestureRecognizer();
    tap.onTap = () => {
      if (isRunningRun) {
        if (draft.trim().length > 0) {
          // Tap while running steers the active run (issue #16).
          void handleSend();
        } else {
          void handleCancel();
        }
      } else if (canSend) {
        void handleSend();
      }
    };
    return [tap];
  }, [canSend, draft, handleCancel, handleSend, isRunningRun]);

  const actionButtonLongPress = useMemo(() => {
    const press = new LongPressGestureRecognizer();
    press.minimumPressDuration = 0.5;
    press.onLongPress = () => {
      if (isRunningRun && draft.trim().length > 0) {
        navigation.push("SendChoice");
      }
    };
    return [press];
  }, [draft, isRunningRun, navigation]);

  const actionButtonGestures = useMemo(
    () => [...actionButtonTap, ...actionButtonLongPress],
    [actionButtonLongPress, actionButtonTap],
  );

  const renderers = useMemo<ListRenderers<ChatRowTypes>>(
    () => ({
      summary: ({ item }) => (
        <View layout={{ paddingHorizontal: 16, paddingTop: 10 }}>
          <CollapsibleBlock
            title="Compacted conversation summary"
            subtitle="context"
            statusColor={colors.accent}
            content={item.data.summary}
            open={item.data.open}
            onToggle={() => toggleBlock("session-summary")}
          />
        </View>
      ),
      user: ({ item }) => (
        <View layout={{ paddingHorizontal: 16, paddingVertical: 6, alignItems: "flex-end" }}>
          <View
            layout={{ maxWidth: "84%", paddingHorizontal: 15, paddingVertical: 10 }}
            style={{
              background: colors.userBubble,
              cornerRadius: 20,
            }}
          >
            <SelectableText fontSize={16} lineHeight={22} color={colors.userBubbleText}>
              {item.data.text}
            </SelectableText>
          </View>
        </View>
      ),
      assistant: ({ item }) => (
        <View layout={{ paddingHorizontal: 16, paddingVertical: 8, alignItems: "stretch" }}>
          {item.data.thinking.map((text, idx) => {
            const key = `thinking-${item.data.id}-${idx}`;
            return (
              <CollapsibleBlock
                key={key}
                title="Thought"
                subtitle={`${text.length} chars`}
                content={text}
                open={Boolean(expandedRef.current[key])}
                onToggle={() => toggleBlock(key)}
              />
            );
          })}

          {item.data.toolCalls.map((call) => {
            const key = `tool-${call.id}`;
            const statusColor =
              call.status === "error"
                ? colors.error
                : call.status === "done"
                  ? colors.success
                  : colors.warning;
            return (
              <CollapsibleBlock
                key={key}
                title={summarizeToolCall(call.name, call.arguments)}
                subtitle={call.status}
                statusColor={statusColor}
                leading={
                  call.status === "running" ? (
                    <ThinkingOrbView
                      state={orbStateForTool(call.name)}
                      size={14}
                      layout={{ width: 14, height: 14 }}
                    />
                  ) : (
                    <ToolIcon name={call.name} isError={call.status === "error"} />
                  )
                }
                content={formatToolBody(call.arguments, call.output)}
                monospace
                open={Boolean(expandedRef.current[key])}
                onToggle={() => toggleBlock(key)}
              />
            );
          })}

          {item.data.text.length > 0 ? <MarkdownView content={item.data.text} /> : null}

          {item.data.durationLabel ? (
            <Text fontSize={12} color={colors.textMuted} layout={{ marginTop: 6 }}>
              {item.data.durationLabel}
            </Text>
          ) : null}
        </View>
      ),
      live: ({ item }) => (
        <View layout={{ paddingHorizontal: 16, paddingVertical: 8, alignItems: "stretch" }}>
          {item.data.thinking.length > 0 ? (
            <CollapsibleBlock
              title={item.data.isRunning ? "Thinking…" : "Thought"}
              subtitle={`${item.data.thinking.length} chars`}
              statusColor={item.data.isRunning ? colors.warning : colors.success}
              leading={
                item.data.isRunning ? (
                  <ThinkingOrbView state="composing" size={14} layout={{ width: 14, height: 14 }} />
                ) : undefined
              }
              content={item.data.thinking}
              open={Boolean(expandedRef.current["live-thinking"])}
              onToggle={() => toggleBlock("live-thinking")}
            />
          ) : null}

          {item.data.toolCalls.map((tool) => {
            const key = `tool-${tool.id}`;
            const statusColor =
              tool.status === "error"
                ? colors.error
                : tool.status === "done"
                  ? colors.success
                  : colors.warning;
            return (
              <CollapsibleBlock
                key={key}
                title={summarizeToolCall(tool.name, tool.arguments)}
                subtitle={tool.status}
                statusColor={statusColor}
                leading={
                  tool.status === "running" ? (
                    <ThinkingOrbView
                      state={orbStateForTool(tool.name)}
                      size={14}
                      layout={{ width: 14, height: 14 }}
                    />
                  ) : (
                    <ToolIcon name={tool.name} isError={tool.status === "error"} />
                  )
                }
                content={formatToolBody(tool.arguments, tool.output)}
                monospace
                open={Boolean(expandedRef.current[key])}
                onToggle={() => toggleBlock(key)}
              />
            );
          })}

          {item.data.text.length > 0 ? (
            <MarkdownView content={item.data.text} isStreaming={item.data.isRunning} />
          ) : item.data.isRunning ? (
            <View
              layout={{ flexDirection: "row", alignItems: "center", gap: 8, marginTop: 2 }}
            >
              <ThinkingOrbView state="composing" size={14} layout={{ width: 14, height: 14 }} />
              <Text fontSize={14} color={colors.textMuted}>
                {item.data.activeModel ? `Running (${item.data.activeModel})…` : "Thinking…"}
              </Text>
            </View>
          ) : null}

          {item.data.elapsedLabel ? (
            <Text fontSize={12} color={colors.textMuted} layout={{ marginTop: 6 }}>
              {item.data.elapsedLabel}
            </Text>
          ) : null}
        </View>
      ),
      error: ({ item }) => (
        <View layout={{ paddingHorizontal: 16, paddingVertical: 6 }}>
          <View
            layout={{ padding: 12, borderWidth: 1 }}
            style={{
              background: colors.surface,
              borderColor: colors.error,
              cornerRadius: 14,
            }}
          >
            <SelectableText fontSize={13} color={colors.error}>
              {item.data.message}
            </SelectableText>
          </View>
        </View>
      ),
      empty: ({ item }) => (
        <View layout={{ paddingVertical: 72, paddingHorizontal: 28, alignItems: "center" }}>
          {item.data.title ? (
            <Text fontSize={19} fontWeight="semibold" color={colors.text} textAlign="center">
              {item.data.title}
            </Text>
          ) : null}
          <Text
            fontSize={14}
            lineHeight={20}
            color={colors.textMuted}
            textAlign="center"
            layout={{ marginTop: item.data.title ? 8 : 0 }}
          >
            {item.data.subtitle}
          </Text>
        </View>
      ),
      anchor: () => <View layout={{ height: 12 }} />,
    }),
    [colors, toggleBlock],
  );

  const anchorItem = useMemo(
    () => ({
      type: "anchor" as const,
      key: `bottom-${anchorEpoch}`,
      alignment: 1,
    }),
    [anchorEpoch],
  );

  const composerBottom = insets.bottom + keyboardInset + 8;
  const glassCardFallback = isLiquidGlassSupported ? undefined : colors.surface;

  const statusDotColor = !sessionId
    ? colors.textMuted
    : stream.isRunning
      ? colors.warning
      : stream.connected
        ? colors.success
        : colors.textMuted;

  const sendButtonBg = stopMode
    ? colors.error
    : canSend
      ? colors.accent
      : isLiquidGlassSupported
        ? undefined
        : colors.surfaceMuted;

  const sendIconTint = stopMode ? 0xffffffff : canSend ? colors.accentText : colors.textMuted;

  return (
    <View layout={{ flex: 1 }} style={{ background: colors.background }}>
      {showGreeting ? (
        // Web parity: the empty chat greets with the profile's bot, the brand
        // and the tagline, centered above the composer.
        <View
          layout={{
            flex: 1,
            alignItems: "center",
            justifyContent: "center",
            paddingHorizontal: 28,
            // Bias upward: the composer overlays the bottom of the screen, so
            // the raw center sits visually too low.
            paddingBottom: 120,
          }}
          gestureRecognizers={dismissKeyboardTap}
        >
          {greetingAvatar ? (
            <BotAvatarView
              botType={greetingAvatar.bot}
              color={greetingAvatar.color}
              shading={greetingAvatar.shading}
              face={greetingAvatar.face}
              state="default"
              size={72}
              layout={{ width: 72, height: 72, marginBottom: 10 }}
            />
          ) : null}
          <Text fontSize={34} fontWeight="semibold" color={colors.text} textAlign="center">
            Zhermex
          </Text>
          <Text
            fontSize={15}
            lineHeight={20}
            color={colors.textMuted}
            textAlign="center"
            layout={{ marginTop: 8 }}
          >
            Ask anything and zhermex will get it done.
          </Text>
        </View>
      ) : (
        <List
          dataSource={dataSource}
          renderers={renderers}
          anchorItem={anchorItem}
          estimatedItemSize={72}
          contentPadding={{
            top: insets.top + 8,
            bottom: composerBottom + 116,
          }}
          onBottomChange={handleBottomChange}
          gestureRecognizers={dismissKeyboardTap}
          layout={{ flex: 1 }}
        />
      )}

      <View
        layout={{
          position: "absolute",
          left: 12,
          right: 12,
          bottom: composerBottom,
        }}
      >
        {!following && !showGreeting ? (
          <View layout={{ alignItems: "center", marginBottom: 10 }}>
            <LiquidGlassView
              interactive
              style={{
                cornerRadius: 20,
                background: glassCardFallback,
              }}
              layout={{
                width: 40,
                height: 40,
                alignItems: "center",
                justifyContent: "center",
              }}
              gestureRecognizers={resumeTap}
            >
              <Image
                image={arrowUpIcon}
                resizeMode="contain"
                layout={{ width: 18, height: 18 }}
                style={{ tintColor: colors.text, rotate: 180 }}
              />
            </LiquidGlassView>
          </View>
        ) : null}
        <LiquidGlassView
          effect="regular"
          style={{
            cornerRadius: 26,
            background: glassCardFallback,
          }}
          layout={{
            paddingTop: 10,
            paddingBottom: 10,
            paddingHorizontal: 12,
          }}
        >
          {queue.length > 0 && (
            <View
              layout={{
                flexDirection: "row",
                flexWrap: "wrap",
                gap: 6,
                alignItems: "center",
                marginBottom: 8,
              }}
            >
              {queue.map((q) => (
                <View
                  key={q.id}
                  layout={{ paddingHorizontal: 10, paddingVertical: 6 }}
                  style={{
                    background: colors.surfaceMuted,
                    cornerRadius: 14,
                  }}
                >
                  <View
                    layout={{
                      flexDirection: "row",
                      alignItems: "center",
                      gap: 8,
                    }}
                  >
                    <Text
                      fontSize={12}
                      color={colors.text}
                      numberOfLines={1}
                      layout={{ maxWidth: 160, flexShrink: 1 }}
                    >
                      {queuedPreview(q)}
                    </Text>
                    <View
                      layout={{ paddingHorizontal: 3 }}
                      gestureRecognizers={queueChipGestures.get(q.id) ?? []}
                    >
                      <Text fontSize={13} color={colors.textMuted}>
                        ×
                      </Text>
                    </View>
                  </View>
                </View>
              ))}
              {!stream.isRunning && (
                <GlassButton
                  label={`Send queued (${queue.length})`}
                  compact
                  onPress={() => void sendQueued()}
                />
              )}
            </View>
          )}

          <TextInput
            ref={inputRef}
            multiline
            placeholder="Message Zhermex…"
            layout={{
              height: undefined,
              minHeight: 38,
              maxHeight: 160,
              paddingHorizontal: 6,
              paddingVertical: 4,
            }}
            onTextChanged={(c) => setDraft(c.text)}
          />

          <View
            layout={{
              flexDirection: "row",
              alignItems: "center",
              justifyContent: "space-between",
              marginTop: 8,
              gap: 10,
            }}
          >
            <View
              layout={{
                flexDirection: "row",
                alignItems: "center",
                paddingHorizontal: 10,
                paddingVertical: 7,
                gap: 6,
                flexShrink: 1,
              }}
              style={{
                cornerRadius: 16,
              }}
              gestureRecognizers={profileChipTap}
            >
              <Text
                fontSize={13}
                fontWeight="medium"
                color={colors.textMuted}
                numberOfLines={1}
                layout={{ flexShrink: 1 }}
              >
                {activeProfile?.display_name ?? "Profile"}
              </Text>
              <Text fontSize={11} color={colors.textMuted}>
                ▾
              </Text>
            </View>

            <View
              layout={{
                flexDirection: "row",
                alignItems: "center",
                paddingHorizontal: 10,
                paddingVertical: 7,
                gap: 6,
                flexShrink: 1,
              }}
              style={{
                cornerRadius: 16,
              }}
              gestureRecognizers={modelChipTap}
            >
              <View
                layout={{ width: 7, height: 7 }}
                style={{ background: statusDotColor, cornerRadius: 4 }}
              />
              <Text
                fontSize={13}
                fontWeight="medium"
                color={colors.textMuted}
                numberOfLines={1}
                layout={{ flexShrink: 1 }}
              >
                {activeModel || defaultModelLabel}
              </Text>
              <Text fontSize={11} color={colors.textMuted}>
                ▾
              </Text>
            </View>

            <LiquidGlassView
              interactive={stopMode || canSend}
              tintColor={stopMode || canSend ? sendButtonBg : undefined}
              style={{
                cornerRadius: 18,
                background: isLiquidGlassSupported
                  ? stopMode || canSend
                    ? sendButtonBg
                    : undefined
                  : sendButtonBg,
                opacity: stopMode || canSend ? 1 : 0.6,
              }}
              layout={{
                width: 36,
                height: 36,
                alignItems: "center",
                justifyContent: "center",
              }}
              gestureRecognizers={actionButtonGestures}
            >
              <Image
                image={stopMode ? stopIcon : arrowUpIcon}
                resizeMode="contain"
                layout={{ width: stopMode ? 15 : 18, height: stopMode ? 15 : 18 }}
                style={{ tintColor: sendIconTint }}
              />
            </LiquidGlassView>
          </View>
        </LiquidGlassView>
      </View>
    </View>
  );
}
