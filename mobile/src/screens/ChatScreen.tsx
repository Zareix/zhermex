import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { BotAvatarView } from "app-botavatar";
import { HorizontalScrollView } from "app-horizontalscroll";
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
import { DEFAULT_UPLOADS_CONFIG, formatNetworkError, zhermexApi } from "../api/client";
import { useSessionStream } from "../api/stream";
import type {
  AttachmentUploadResponse,
  ContentPart,
  LiveToolCall,
  MessageRecord,
  QueuedMessageRecord,
  RunRecord,
  SessionRecord,
  UploadsConfig,
} from "../api/types";
import type { PickedAttachment } from "app-attachmentpicker";
import arrowUpIcon from "../assets/icons/arrow-up.svg";
import paperclipIcon from "../assets/icons/paperclip.svg";
import stopIcon from "../assets/icons/stop.svg";
import { CollapsibleBlock } from "../components/CollapsibleBlock";
import { GlassButton } from "../components/GlassButton";
import { MarkdownView } from "../components/MarkdownView";
import { ToolIcon } from "../components/ToolIcon";
import { useAuth } from "../context/AuthContext";
import { chatBridge } from "../lib/chatBridge";
import {
  attachmentBridge,
  attachmentPicker,
  attachmentsFromParts,
  formatBytes,
  getLocalImageLoader,
  getRemoteAttachmentLoader,
  type MessageAttachmentInfo,
} from "../lib/attachments";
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
  user: { id: string; text: string; attachments: MessageAttachmentInfo[] };
  assistant: {
    id: string;
    thinking: string[];
    toolCalls: ResolvedToolCall[];
    text: string;
    attachments: MessageAttachmentInfo[];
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

/** A picked file kept in the composer until the message is sent or removed. */
interface DraftAttachment {
  localId: string;
  path: string;
  filename: string;
  mimeType: string;
  sizeBytes: number;
  isImage: boolean;
  status: "uploading" | "ready" | "error";
  record?: AttachmentUploadResponse;
  error?: string;
}

/** Plain preview of a queued message: attachment count + first text parts. */
function queuedPreview(q: QueuedMessageRecord): string {
  const text = q.parts
    .filter((p): p is Extract<ContentPart, { type: "text" }> => p.type === "text")
    .map((p) => p.text)
    .join(" ")
    .trim();
  const attachmentCount = q.parts.filter((p) => p.type === "attachment").length;
  const segments: string[] = [];
  if (attachmentCount > 0) segments.push(`📎 ${attachmentCount}`);
  if (text.length > 0) segments.push(text);
  return segments.join(" · ") || "(empty)";
}

function areAttachmentsEqual(a: MessageAttachmentInfo[], b: MessageAttachmentInfo[]): boolean {
  return (
    a.length === b.length &&
    a.every((att, idx) => {
      const other = b[idx];
      return (
        att.id === other?.id &&
        att.localPath === other?.localPath &&
        att.filename === other?.filename &&
        att.sizeBytes === other?.sizeBytes
      );
    })
  );
}

function createChatSource() {
  return createListDataSource<ChatRowTypes>({
    isContentEqualByType: {
      summary: (a, b) => a.data.summary === b.data.summary && a.data.open === b.data.open,
      user: (a, b) =>
        a.data.id === b.data.id &&
        a.data.text === b.data.text &&
        areAttachmentsEqual(a.data.attachments, b.data.attachments),
      assistant: (a, b) =>
        a.data.id === b.data.id &&
        a.data.text === b.data.text &&
        a.data.durationLabel === b.data.durationLabel &&
        a.data.expandedKey === b.data.expandedKey &&
        areAttachmentsEqual(a.data.attachments, b.data.attachments) &&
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

/** Tappable image thumbnail in a committed message row. */
function MessageAttachmentImage({ attachment }: { attachment: MessageAttachmentInfo }) {
  const { colors } = useTheme();
  const navigation = useNavigation<StackNavigationProp<ChatStackParamList>>();

  const tap = useMemo(() => {
    const gesture = new TapGestureRecognizer();
    gesture.onTap = () => {
      navigation.push("AttachmentPreview", {
        id: attachment.id,
        localPath: attachment.localPath,
        filename: attachment.filename,
        mimeType: attachment.mimeType,
        sizeBytes: attachment.sizeBytes,
      });
    };
    return [gesture];
  }, [attachment, navigation]);

  const loader = attachment.localPath
    ? getLocalImageLoader(attachment.localPath)
    : attachment.id
      ? getRemoteAttachmentLoader(attachment.id)
      : null;
  if (!loader) return null;

  return (
    <View
      layout={{ width: 110, height: 110, overflow: "hidden" }}
      style={{ background: colors.surfaceMuted, cornerRadius: 14 }}
      gestureRecognizers={tap}
    >
      <Image
        image={loader}
        resizeMode="cover"
        recyclingKey={attachment.localPath ?? attachment.id ?? attachment.filename}
        androidEnableHardwareBitmap
        layout={{ width: 110, height: 110 }}
      />
    </View>
  );
}

/** Compact non-image file card in a committed message row. */
function MessageAttachmentFile({ attachment }: { attachment: MessageAttachmentInfo }) {
  const { colors } = useTheme();
  return (
    <View
      layout={{ paddingHorizontal: 12, paddingVertical: 8, borderWidth: 1, maxWidth: "84%" }}
      style={{ background: colors.surfaceMuted, borderColor: colors.border, cornerRadius: 14 }}
    >
      <Text fontSize={13} fontWeight="medium" color={colors.text} numberOfLines={2} iosRenderer="label">
        {attachment.filename}
      </Text>
      <Text fontSize={11} color={colors.textMuted} iosRenderer="label" layout={{ marginTop: 2 }}>
        {attachment.sizeBytes > 0 ? formatBytes(attachment.sizeBytes) : attachment.mimeType}
      </Text>
    </View>
  );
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
  const [draftAttachments, setDraftAttachments] = useState<DraftAttachment[]>([]);
  const [attachmentNotice, setAttachmentNotice] = useState<string | null>(null);
  const [uploadsConfig, setUploadsConfig] = useState<UploadsConfig>(DEFAULT_UPLOADS_CONFIG);
  const [supportsVision, setSupportsVision] = useState<boolean | null>(null);
  const [hasVisionFallback, setHasVisionFallback] = useState(false);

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
  const sessionIdRef = useRef(sessionId);
  sessionIdRef.current = sessionId;
  const draftAttachmentsRef = useRef<DraftAttachment[]>([]);
  draftAttachmentsRef.current = draftAttachments;
  const uploadsRef = useRef(uploadsConfig);
  uploadsRef.current = uploadsConfig;
  const supportsVisionRef = useRef(supportsVision);
  supportsVisionRef.current = supportsVision;
  const hasVisionFallbackRef = useRef(hasVisionFallback);
  hasVisionFallbackRef.current = hasVisionFallback;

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
        // Attachment limits + vision fallback for the composer (issue #28).
        if (cfg.global?.uploads) setUploadsConfig(cfg.global.uploads);
        setHasVisionFallback(Boolean(cfg.profile.vision_model));
      })
      .catch(() => {
        // Non-fatal
      });
  }, []);

  // Vision capability of the effective model (override or profile default).
  const refreshVision = useCallback((modelOverride: string | null) => {
    void zhermexApi
      .getConfig()
      .then((cfg) => {
        const model = modelOverride ?? cfg.profile.model.name;
        if (!model) {
          setSupportsVision(null);
          return undefined;
        }
        return zhermexApi
          .listProviderModels(cfg.profile.model.provider)
          .then((res) => {
            setSupportsVision(
              res.supported
                ? (res.models.find((m) => m.id === model)?.supports_vision ?? null)
                : null,
            );
          });
      })
      .catch(() => {
        // Non-fatal: keep the previous capability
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
    setDraftAttachments([]);
    setAttachmentNotice(null);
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
      refreshVision(activeModelRef.current);
      if (sessionId) {
        void loadSessionDetail(sessionId, false);
      }
    });
    return unsubscribe;
  }, [loadDefaultModel, loadSessionDetail, navigation, refreshVision, sessionId]);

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
          const attachments = attachmentsFromParts(msg.parts);
          rows.push({
            type: "user",
            key: `u-${msg.id}`,
            data: {
              id: msg.id,
              text: text || (attachments.length > 0 ? "" : "(attachment)"),
              attachments,
            },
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
        const attachments = attachmentsFromParts(msg.parts);

        if (thinking.length === 0 && toolCalls.length === 0 && text.length === 0 && attachments.length === 0) continue;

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
            attachments,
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
      attachments: DraftAttachment[] = [],
    ) => {
      const text = rawText.trim();
      const used = attachments.filter((d) => d.record);
      if ((text.length === 0 && used.length === 0) || sending) return;

      const parts: ContentPart[] = [];
      if (text.length > 0) parts.push({ type: "text", text });
      for (const d of used) {
        if (!d.record) continue;
        parts.push({
          type: "attachment",
          id: d.record.id,
          filename: d.record.filename,
          mime_type: d.record.mime_type,
          size_bytes: d.record.size_bytes,
        });
      }
      // Removes temp files of sent drafts and drops them from the strip.
      const clearUsed = () => {
        for (const d of used) attachmentPicker.removeTempFile(d.path);
        const usedIds = new Set(used.map((d) => d.localId));
        setDraftAttachments((prev) => prev.filter((d) => !usedIds.has(d.localId)));
      };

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
          parts,
          usage: null,
          created_at: new Date().toISOString(),
        };
        optimisticId = optimisticMessage.id;
        setMessages((prev) => [...prev, optimisticMessage]);
        setAnchorEpoch((e) => e + 1);
        setFollowing(true);

        if (runningRef.current && targetSessionId) {
          // Steer the active run instead of failing with 409 (issue #16).
          await zhermexApi.steerSession(targetSessionId, { parts });
          clearUsed();
          return;
        }

        const sent = await zhermexApi.sendMessage(targetSessionId, { parts });
        setInitialActiveRunId(sent.run_id);
        clearUsed();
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
    await sendText(
      draft,
      undefined,
      draftAttachments.filter((d) => d.status === "ready"),
    );
  }, [draft, draftAttachments, sendText]);

  // Queue the draft for after the current run (issue #17).
  const handleQueue = useCallback(async () => {
    const text = draft.trim();
    const used = draftAttachments.filter((d) => d.status === "ready" && d.record);
    if ((text.length === 0 && used.length === 0) || !sessionId) return;
    const parts: ContentPart[] = [];
    if (text.length > 0) parts.push({ type: "text", text });
    for (const d of used) {
      if (!d.record) continue;
      parts.push({
        type: "attachment",
        id: d.record.id,
        filename: d.record.filename,
        mime_type: d.record.mime_type,
        size_bytes: d.record.size_bytes,
      });
    }
    setDraft("");
    inputRef.current?.setText("");
    await Keyboard.dismiss();
    try {
      await zhermexApi.sendMessage(sessionId, { parts }, { queue: true });
      for (const d of used) attachmentPicker.removeTempFile(d.path);
      const usedIds = new Set(used.map((d) => d.localId));
      setDraftAttachments((prev) => prev.filter((d) => !usedIds.has(d.localId)));
      fetchQueue();
    } catch (err) {
      setError(formatNetworkError(err));
      setDraft(text);
      inputRef.current?.setText(text);
    }
  }, [draft, draftAttachments, fetchQueue, sessionId]);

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

  // ----- Attachments (issue #28) -------------------------------------------

  const startUpload = useCallback((item: PickedAttachment) => {
    const localId = `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    setDraftAttachments((prev) => [
      ...prev,
      {
        localId,
        path: item.path,
        filename: item.filename,
        mimeType: item.mimeType,
        sizeBytes: item.sizeBytes,
        isImage: item.isImage,
        status: "uploading",
      },
    ]);
    void zhermexApi
      .uploadAttachment(item, sessionIdRef.current)
      .then((record) => {
        // Removed while uploading: the server record is now an orphan.
        if (!draftAttachmentsRef.current.some((d) => d.localId === localId)) {
          void zhermexApi.deleteAttachment(record.id).catch(() => {});
          attachmentPicker.removeTempFile(item.path);
          return;
        }
        setDraftAttachments((prev) =>
          prev.map((d) => (d.localId === localId ? { ...d, status: "ready", record } : d)),
        );
      })
      .catch((err) => {
        setDraftAttachments((prev) => prev.filter((d) => d.localId !== localId));
        attachmentPicker.removeTempFile(item.path);
        setAttachmentNotice(formatNetworkError(err));
      });
  }, []);

  const handleIncomingFiles = useCallback(
    (items: PickedAttachment[]) => {
      if (items.length === 0) return;
      const visionBlocked = supportsVisionRef.current === false && !hasVisionFallbackRef.current;
      const limits = uploadsRef.current;
      const current = draftAttachmentsRef.current;
      let slots = limits.max_files_per_message - current.length;
      let totalBytes = current.reduce((sum, d) => sum + d.sizeBytes, 0);
      const accepted: PickedAttachment[] = [];
      let notice: string | null = null;

      for (const item of items) {
        if (slots <= 0) {
          notice = `Maximum ${limits.max_files_per_message} attachments per message`;
          attachmentPicker.removeTempFile(item.path);
          continue;
        }
        if (item.sizeBytes > limits.max_file_bytes) {
          notice = `"${item.filename}" exceeds the ${formatBytes(limits.max_file_bytes)} limit`;
          attachmentPicker.removeTempFile(item.path);
          continue;
        }
        if (totalBytes + item.sizeBytes > limits.max_message_total_bytes) {
          notice = `Total attachments exceed ${formatBytes(limits.max_message_total_bytes)}`;
          attachmentPicker.removeTempFile(item.path);
          continue;
        }
        if (item.isImage && visionBlocked) {
          notice = "Current model does not support images";
          attachmentPicker.removeTempFile(item.path);
          continue;
        }
        accepted.push(item);
        slots -= 1;
        totalBytes += item.sizeBytes;
      }

      if (notice) setAttachmentNotice(notice);
      for (const item of accepted) startUpload(item);
    },
    [startUpload],
  );

  const handleIncomingFilesRef = useRef(handleIncomingFiles);
  handleIncomingFilesRef.current = handleIncomingFiles;

  const removeDraftAttachment = useCallback((localId: string) => {
    const target = draftAttachmentsRef.current.find((d) => d.localId === localId);
    setDraftAttachments((prev) => prev.filter((d) => d.localId !== localId));
    setAttachmentNotice(null);
    if (!target) return;
    if (target.record) {
      void zhermexApi.deleteAttachment(target.record.id).catch(() => {});
    }
    attachmentPicker.removeTempFile(target.path);
  }, []);

  const draftRemoveGestures = useMemo(() => {
    const map = new Map<string, TapGestureRecognizer[]>();
    for (const d of draftAttachments) {
      const tap = new TapGestureRecognizer();
      tap.onTap = () => removeDraftAttachment(d.localId);
      map.set(d.localId, [tap]);
    }
    return map;
  }, [draftAttachments, removeDraftAttachment]);

  // Native paste hook: UITextView paste with image/file content in the
  // clipboard feeds straight into the attachment pipeline.
  useEffect(() => {
    attachmentPicker.setOnPasteAttachments((items) => handleIncomingFilesRef.current(items));
    return () => {
      attachmentPicker.setOnPasteAttachments(undefined);
    };
  }, []);

  // Picker sheet actions: the sheet pops itself first, then we present the
  // native picker from here.
  useEffect(() => {
    return attachmentBridge.subscribeActions((action) => {
      const slots = uploadsRef.current.max_files_per_message - draftAttachmentsRef.current.length;
      if (slots <= 0) {
        setAttachmentNotice(
          `Maximum ${uploadsRef.current.max_files_per_message} attachments per message`,
        );
        return;
      }
      const pick =
        action === "pick_images"
          ? attachmentPicker.pickImages(slots)
          : action === "pick_files"
            ? attachmentPicker.pickFiles(slots)
            : attachmentPicker.readClipboardAttachments();
      void pick
        .then((items) => handleIncomingFilesRef.current(items))
        .catch(() => {
          // User cancelled or the system picker failed: nothing to clean up.
        });
    });
  }, []);

  // Unmount: temp files of unsent drafts + orphaned server records.
  useEffect(() => {
    return () => {
      for (const d of draftAttachmentsRef.current) {
        if (d.record) void zhermexApi.deleteAttachment(d.record.id).catch(() => {});
        attachmentPicker.removeTempFile(d.path);
      }
    };
  }, []);

  // ----- End attachments ----------------------------------------------------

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
  const activeModelRef = useRef<string | null>(activeModel);
  activeModelRef.current = activeModel;

  useEffect(() => {
    refreshVision(activeModel);
  }, [activeModel, refreshVision]);

  const isRunningRun = Boolean(stream.isRunning && stream.activeRunId);
  const readyAttachments = draftAttachments.filter((d) => d.status === "ready" && d.record);
  const isUploadingAttachments = draftAttachments.some((d) => d.status === "uploading");
  const canSend =
    !sending &&
    (draft.trim().length > 0 || readyAttachments.length > 0) &&
    !isUploadingAttachments;
  // While a run is active: empty input shows the stop button; typing (or
  // ready attachments) switches back to the send button, which steers (tap) /
  // queues (long-press).
  const stopMode = isRunningRun && !canSend;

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

  const attachChipTap = useMemo(() => {
    const tap = new TapGestureRecognizer();
    tap.onTap = () => {
      void Keyboard.dismiss();
      navigation.push("AttachmentPicker", {
        supportsVision,
        hasVisionFallback,
      });
    };
    return [tap];
  }, [hasVisionFallback, navigation, supportsVision]);

  const noticeDismissTap = useMemo(() => {
    const tap = new TapGestureRecognizer();
    tap.onTap = () => setAttachmentNotice(null);
    return [tap];
  }, []);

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
      user: ({ item }) => {
        const { text, attachments } = item.data;
        const images = attachments.filter((a) => a.isImage);
        const files = attachments.filter((a) => !a.isImage);
        return (
          <View layout={{ paddingHorizontal: 16, paddingVertical: 6, alignItems: "flex-end" }}>
            {images.length > 0 ? (
              <HorizontalScrollView
                showsHorizontalScrollIndicator={false}
                layout={{ marginBottom: files.length > 0 || text.length > 0 ? 6 : 0 }}
              >
                <View layout={{ flexDirection: "row", gap: 8 }}>
                  {images.map((att) => (
                    <MessageAttachmentImage
                      key={att.id ?? att.localPath ?? att.filename}
                      attachment={att}
                    />
                  ))}
                </View>
              </HorizontalScrollView>
            ) : null}
            {files.map((att) => (
              <View
                key={att.id ?? att.localPath ?? att.filename}
                layout={{ marginBottom: text.length > 0 ? 6 : 0 }}
              >
                <MessageAttachmentFile attachment={att} />
              </View>
            ))}
            {text.length > 0 ? (
              <View
                layout={{ maxWidth: "84%", paddingHorizontal: 15, paddingVertical: 10 }}
                style={{
                  background: colors.userBubble,
                  cornerRadius: 20,
                }}
              >
                <SelectableText fontSize={16} lineHeight={22} color={colors.userBubbleText}>
                  {text}
                </SelectableText>
              </View>
            ) : null}
          </View>
        );
      },
      assistant: ({ item }) => {
        const images = item.data.attachments.filter((a) => a.isImage);
        const files = item.data.attachments.filter((a) => !a.isImage);
        return (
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

            {images.length > 0 ? (
              <HorizontalScrollView
                showsHorizontalScrollIndicator={false}
                layout={{ marginTop: item.data.text.length > 0 ? 8 : 0 }}
              >
                <View layout={{ flexDirection: "row", gap: 8 }}>
                  {images.map((att, idx) => (
                    <MessageAttachmentImage
                      key={att.id ?? att.localPath ?? `${att.filename}-${idx}`}
                      attachment={att}
                    />
                  ))}
                </View>
              </HorizontalScrollView>
            ) : null}

            {files.map((att, idx) => (
              <View
                key={att.id ?? att.localPath ?? `${att.filename}-${idx}`}
                layout={{ marginTop: 6, alignSelf: "flex-start" }}
              >
                <MessageAttachmentFile attachment={att} />
              </View>
            ))}

            {item.data.durationLabel ? (
              <Text fontSize={12} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text" layout={{ marginTop: 6 }}>
                {item.data.durationLabel}
              </Text>
            ) : null}
          </View>
        );
      },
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
              <Text fontSize={14} color={colors.textMuted} iosRenderer="label">
                {item.data.activeModel ? `Running (${item.data.activeModel})…` : "Thinking…"}
              </Text>
            </View>
          ) : null}

          {item.data.elapsedLabel ? (
            <Text
              fontSize={12}
              color={colors.textMuted}
              numberOfLines={1}
              iosRenderer="core-text"
              layout={{ marginTop: 6 }}
            >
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
            <Text fontSize={19} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text" textAlign="center">
              {item.data.title}
            </Text>
          ) : null}
          <Text
            fontSize={14}
            lineHeight={20}
            color={colors.textMuted}
            textAlign="center"
            iosRenderer="label"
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
          <Text fontSize={34} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text" textAlign="center">
            Zhermex
          </Text>
          <Text
            fontSize={15}
            lineHeight={20}
            color={colors.textMuted}
            textAlign="center"
            iosRenderer="label"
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
        {attachmentNotice ? (
          <View
            layout={{
              flexDirection: "row",
              alignItems: "center",
              gap: 8,
              marginBottom: 8,
            }}
          >
            <View
              layout={{ flex: 1, padding: 10, borderWidth: 1 }}
              style={{ background: colors.surface, borderColor: colors.error, cornerRadius: 12 }}
            >
              <SelectableText fontSize={13} color={colors.error}>
                {attachmentNotice}
              </SelectableText>
            </View>
            <View
              layout={{ paddingHorizontal: 10, paddingVertical: 8 }}
              style={{ background: colors.surfaceMuted, cornerRadius: 12 }}
              gestureRecognizers={noticeDismissTap}
            >
              <Text fontSize={13} fontWeight="semibold" color={colors.text} numberOfLines={1} iosRenderer="core-text">
                ✕
              </Text>
            </View>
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
                      iosRenderer="core-text"
                      layout={{ maxWidth: 160, flexShrink: 1 }}
                    >
                      {queuedPreview(q)}
                    </Text>
                    <View
                      layout={{ paddingHorizontal: 3 }}
                      gestureRecognizers={queueChipGestures.get(q.id) ?? []}
                    >
                      <Text fontSize={13} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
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

          <HorizontalScrollView
            showsHorizontalScrollIndicator={false}
            layout={{ marginBottom: 8 }}
          >
            <View layout={{ flexDirection: "row", gap: 8 }}>
              {draftAttachments.map((item) =>
                item.isImage ? (
                  <View
                    key={item.localId}
                    layout={{ width: 64, height: 64, overflow: "hidden" }}
                    style={{ background: colors.surfaceMuted, cornerRadius: 10 }}
                  >
                    <Image
                      image={getLocalImageLoader(item.path)}
                      resizeMode="cover"
                      recyclingKey={item.path}
                      androidEnableHardwareBitmap
                      layout={{ width: 64, height: 64 }}
                    />
                    <View
                      layout={{
                        position: "absolute",
                        right: 2,
                        bottom: 2,
                        width: 18,
                        height: 18,
                        alignItems: "center",
                        justifyContent: "center",
                      }}
                      style={{ background: colors.userBubble, cornerRadius: 9 }}
                      gestureRecognizers={draftRemoveGestures.get(item.localId) ?? []}
                    >
                      <Text fontSize={11} color={colors.userBubbleText} numberOfLines={1} iosRenderer="core-text">
                        ×
                      </Text>
                    </View>
                  </View>
                ) : (
                  <View
                    key={item.localId}
                    layout={{ width: 150, paddingVertical: 8, paddingHorizontal: 10 }}
                    style={{ background: colors.surfaceMuted, cornerRadius: 10 }}
                  >
                    <View
                      layout={{ flexDirection: "row", alignItems: "flex-start", gap: 6 }}
                    >
                      <Text
                        fontSize={13}
                        fontWeight="medium"
                        color={colors.text}
                        numberOfLines={2}
                        iosRenderer="label"
                        layout={{ flexShrink: 1 }}
                      >
                        {item.filename}
                      </Text>
                      <View
                        layout={{ paddingHorizontal: 4 }}
                        gestureRecognizers={draftRemoveGestures.get(item.localId) ?? []}
                      >
                        <Text fontSize={13} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                          ×
                        </Text>
                      </View>
                    </View>
                    <Text fontSize={11} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text" layout={{ marginTop: 2 }}>
                      {item.status === "uploading" ? "Uploading…" : formatBytes(item.sizeBytes)}
                    </Text>
                  </View>
                ),
              )}
            </View>
          </HorizontalScrollView>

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
              layout={{ flexDirection: "row", alignItems: "center", gap: 8, flexShrink: 1 }}
            >
              <LiquidGlassView
                interactive
                style={{
                  cornerRadius: 16,
                  background: isLiquidGlassSupported ? undefined : colors.surfaceMuted,
                }}
                layout={{
                  width: 32,
                  height: 32,
                  alignItems: "center",
                  justifyContent: "center",
                }}
                gestureRecognizers={attachChipTap}
              >
                <Image
                  image={paperclipIcon}
                  resizeMode="contain"
                  layout={{ width: 16, height: 16 }}
                  style={{ tintColor: colors.text }}
                />
              </LiquidGlassView>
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
                  iosRenderer="core-text"
                  layout={{ flexShrink: 1 }}
                >
                  {activeProfile?.display_name ?? "Profile"}
                </Text>
                <Text fontSize={11} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
                  ▾
                </Text>
              </View>
            </View>

            <View layout={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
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
                iosRenderer="core-text"
                layout={{ flexShrink: 1 }}
              >
                {activeModel || defaultModelLabel}
              </Text>
              <Text fontSize={11} color={colors.textMuted} numberOfLines={1} iosRenderer="core-text">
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
          </View>
        </LiquidGlassView>
      </View>
    </View>
  );
}
