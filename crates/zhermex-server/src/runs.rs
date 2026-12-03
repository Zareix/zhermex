use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use chrono::Utc;
use futures::StreamExt;
use tokio::sync::{RwLock, broadcast, mpsc};
use tokio_util::sync::CancellationToken;
use tracing::Instrument;
use zhermex_core::config::ProfileConfig;
use zhermex_core::context::ContextBuilder;
use zhermex_core::events::{RunEventKind, SessionEvent};
use zhermex_core::traits::{
    ChatMessage, ChatRequest, ContentPart, LlmEvent, LlmProvider, MessageRole, Notification,
    TokenUsage, ToolContext, ToolOutput,
};
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::{MessageRecord, ProfileStore, RunRecord, SessionRecord};
use zhermex_tools::build_builtin_registry;
use zhermex_tools::notify::build_notifier;
use zhermex_tools::sessions::SessionLifecycleHook;

use crate::state::AppState;
use crate::telemetry::{MAX_CAPTURED_CONTENT_CHARS, clip_trace_content, extract_mcp_server};

#[derive(Debug, Clone, Default)]
pub struct RunTraceContext {
    pub request_id: Option<String>,
    pub user_id: Option<String>,
}

const BROADCAST_CAPACITY: usize = 512;
const DELTA_FLUSH_INTERVAL: Duration = Duration::from_millis(50);
const TOOL_OUTPUT_FLUSH_INTERVAL: Duration = Duration::from_millis(80);
const MAX_TOOL_ITERATIONS: usize = 25;
const COMPACTION_KEEP_RECENT_MESSAGES: usize = 6;
const AUTO_TITLE_TIMEOUT: Duration = Duration::from_secs(20);
const AUTO_TITLE_MAX_CHARS: usize = 60;

type SessionKey = (String, String); // (profile_slug, session_id)

#[derive(Clone, Default)]
pub struct RunManager {
    channels: Arc<RwLock<HashMap<SessionKey, broadcast::Sender<SessionEvent>>>>,
    active_runs: Arc<RwLock<HashMap<String, CancellationToken>>>,
    active_sessions: Arc<RwLock<HashMap<SessionKey, String>>>,
}

impl RunManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn subscribe(
        &self,
        profile_slug: &str,
        session_id: &str,
    ) -> broadcast::Receiver<SessionEvent> {
        let key = (profile_slug.to_string(), session_id.to_string());
        if let Some(tx) = self.channels.read().await.get(&key) {
            return tx.subscribe();
        }
        let mut map = self.channels.write().await;
        let tx = map
            .entry(key)
            .or_insert_with(|| broadcast::channel(BROADCAST_CAPACITY).0);
        tx.subscribe()
    }

    async fn sender(
        &self,
        profile_slug: &str,
        session_id: &str,
    ) -> broadcast::Sender<SessionEvent> {
        let key = (profile_slug.to_string(), session_id.to_string());
        if let Some(tx) = self.channels.read().await.get(&key) {
            return tx.clone();
        }
        let mut map = self.channels.write().await;
        map.entry(key)
            .or_insert_with(|| broadcast::channel(BROADCAST_CAPACITY).0)
            .clone()
    }

    pub async fn is_session_running(&self, profile_slug: &str, session_id: &str) -> bool {
        self.active_sessions
            .read()
            .await
            .contains_key(&(profile_slug.to_string(), session_id.to_string()))
    }

    pub async fn active_session_ids(&self, profile_slug: &str) -> Vec<String> {
        self.active_sessions
            .read()
            .await
            .keys()
            .filter(|(p, _)| p == profile_slug)
            .map(|(_, sid)| sid.clone())
            .collect()
    }

    pub async fn active_runs_count(&self) -> usize {
        self.active_runs.read().await.len()
    }

    pub async fn cancel_run(&self, run_id: &str) -> bool {
        if let Some(cancel) = self.active_runs.read().await.get(run_id) {
            cancel.cancel();
            return true;
        }
        false
    }

    pub async fn cancel_session(&self, profile_slug: &str, session_id: &str) -> bool {
        let run_id = self
            .active_sessions
            .read()
            .await
            .get(&(profile_slug.to_string(), session_id.to_string()))
            .cloned();
        if let Some(id) = run_id {
            return self.cancel_run(&id).await;
        }
        false
    }

    pub async fn start_user_message_run(
        &self,
        state: AppState,
        profile_slug: String,
        session_id: String,
        parts: Vec<ContentPart>,
    ) -> Result<(RunRecord, MessageRecord)> {
        self.start_user_message_run_traced(
            state,
            profile_slug,
            session_id,
            parts,
            RunTraceContext::default(),
        )
        .await
    }

    pub async fn start_user_message_run_traced(
        &self,
        state: AppState,
        profile_slug: String,
        session_id: String,
        parts: Vec<ContentPart>,
        trace_ctx: RunTraceContext,
    ) -> Result<(RunRecord, MessageRecord)> {
        if parts.is_empty() {
            return Err(ZhermexError::Validation(
                "message content must not be empty".to_string(),
            ));
        }

        let key = (profile_slug.clone(), session_id.clone());
        if self.active_sessions.read().await.contains_key(&key) {
            return Err(ZhermexError::Conflict(
                "a run is already in progress for this session".to_string(),
            ));
        }

        let store = state.profile_store(&profile_slug).await?;
        let session = store
            .get_session(&session_id)?
            .ok_or_else(|| ZhermexError::NotFound(format!("session '{session_id}' not found")))?;

        let is_first_message = store.count_messages(&session_id)? == 0;
        let user_msg = store.insert_message(&session_id, None, MessageRole::User, &parts, None)?;

        let first_text = parts.iter().find_map(|p| match p {
            ContentPart::Text { text } => {
                let t = text.trim();
                (!t.is_empty()).then(|| t.to_string())
            }
            _ => None,
        });

        let mut session_title = session.title.clone();
        let mut auto_rename_seed: Option<(String, String)> = None;
        if session.title == "New chat"
            && let Some(ref text) = first_text
        {
            let placeholder = derive_session_title(text);
            if !placeholder.is_empty() {
                let _ = store.update_session(&session_id, Some(&placeholder), None, None);
                session_title = placeholder.clone();
            }
            if is_first_message && session.source != "cron" {
                auto_rename_seed = Some((text.clone(), session_title.clone()));
            }
        }

        let profile_layout = state.home.profile(&profile_slug)?;
        let profile_cfg = ProfileConfig::load_or_create(&profile_layout.config_path())?;
        let model_name = session
            .model_override
            .clone()
            .unwrap_or_else(|| profile_cfg.model.name.clone());

        let run = store.create_run(&session_id, &model_name)?;
        let cancel = CancellationToken::new();

        {
            let mut active_sessions = self.active_sessions.write().await;
            if active_sessions.contains_key(&key) {
                let _ = store.finish_run(&run.id, "cancelled", Some("concurrent run"), None);
                return Err(ZhermexError::Conflict(
                    "a run is already in progress for this session".to_string(),
                ));
            }
            active_sessions.insert(key.clone(), run.id.clone());
        }
        self.active_runs
            .write()
            .await
            .insert(run.id.clone(), cancel.clone());

        let run_source = if is_cron_session(Some(&session)) {
            "cron"
        } else {
            "chat"
        };
        let req_id_str = trace_ctx.request_id.as_deref().unwrap_or("");
        let user_id_str = trace_ctx.user_id.as_deref().unwrap_or("");

        if let Some((prompt_text, placeholder_title)) = auto_rename_seed {
            let title_manager = self.clone();
            let title_state = state.clone();
            let title_store = store.clone();
            let title_slug = profile_slug.clone();
            let title_sid = session_id.clone();
            let title_run_id = run.id.clone();
            let title_model = model_name.clone();
            let title_cfg = profile_cfg.clone();
            let title_span = tracing::info_span!(
                "session.auto_title",
                run_id = %run.id,
                session_id = %session_id,
                profile = %profile_slug,
                request_id = %req_id_str,
                user_id = %user_id_str,
            );
            tokio::spawn(
                async move {
                    auto_rename_session_in_background(
                        title_manager,
                        title_state,
                        title_store,
                        title_slug,
                        title_sid,
                        title_run_id,
                        title_model,
                        title_cfg,
                        prompt_text,
                        placeholder_title,
                    )
                    .await;
                }
                .instrument(title_span),
            );
        }

        let manager = self.clone();
        let run_id = run.id.clone();
        let run_model = model_name.clone();
        let run_span = tracing::info_span!(
            "agent.run",
            otel.name = "agent.run",
            run_id = %run_id,
            session_id = %session_id,
            profile = %profile_slug,
            source = %run_source,
            request_id = %req_id_str,
            user_id = %user_id_str,
            "gen_ai.system" = %profile_cfg.model.provider,
            "gen_ai.request.model" = %run_model,
            status = tracing::field::Empty,
            turns = tracing::field::Empty,
            "gen_ai.usage.input_tokens" = tracing::field::Empty,
            "gen_ai.usage.output_tokens" = tracing::field::Empty,
            total_tokens = tracing::field::Empty,
            ttft_ms = tracing::field::Empty,
            duration_ms = tracing::field::Empty,
            error = tracing::field::Empty,
        );
        let run_span_for_task = run_span.clone();
        tokio::spawn(
            async move {
                let started_at = Instant::now();
                let outcome = execute_run(
                    &manager,
                    &state,
                    &store,
                    &profile_slug,
                    &session_id,
                    &run_id,
                    &run_model,
                    run_source,
                    &profile_cfg,
                    cancel,
                )
                .await;

                let duration_ms = started_at.elapsed().as_millis() as u64;
                let failed_err = outcome.as_ref().err().map(ToString::to_string);
                match outcome {
                    Ok(summary) => {
                        run_span_for_task.record("status", summary.status);
                        run_span_for_task.record("turns", summary.turns_count);
                        run_span_for_task.record("duration_ms", duration_ms);
                        if let Some(ttft) = summary.ttft_ms {
                            run_span_for_task.record("ttft_ms", ttft);
                        }
                        if let Some(ref u) = summary.usage {
                            run_span_for_task.record("gen_ai.usage.input_tokens", u.prompt_tokens);
                            run_span_for_task
                                .record("gen_ai.usage.output_tokens", u.completion_tokens);
                            run_span_for_task.record("total_tokens", u.total_tokens);
                        }
                        tracing::info!(
                            event = "run.finished",
                            run_id = %run_id,
                            session_id = %session_id,
                            profile = %profile_slug,
                            source = %run_source,
                            model = %run_model,
                            status = %summary.status,
                            turns = summary.turns_count,
                            duration_ms,
                            ttft_ms = ?summary.ttft_ms,
                            prompt_tokens = summary.usage.as_ref().map(|u| u.prompt_tokens).unwrap_or(0),
                            completion_tokens = summary.usage.as_ref().map(|u| u.completion_tokens).unwrap_or(0),
                            total_tokens = summary.usage.as_ref().map(|u| u.total_tokens).unwrap_or(0),
                            "run.finished"
                        );
                    }
                    Err(err) => {
                        run_span_for_task.record("status", "failed");
                        run_span_for_task.record("duration_ms", duration_ms);
                        run_span_for_task.record("error", tracing::field::display(&err));
                        let session_still_exists =
                            store.get_session(&session_id).ok().flatten().is_some();
                        if session_still_exists {
                            tracing::error!(
                                event = "run.finished",
                                run_id = %run_id,
                                session_id = %session_id,
                                profile = %profile_slug,
                                source = %run_source,
                                model = %run_model,
                                status = "failed",
                                duration_ms,
                                error = %err,
                                "run.finished"
                            );
                            let _ = store.finish_run_with_metrics(
                                &run_id,
                                "failed",
                                Some(&err.to_string()),
                                None,
                                None,
                                0,
                                Some(duration_ms as i64),
                            );
                            let _ = emit_event(
                                &manager,
                                &store,
                                &profile_slug,
                                &session_id,
                                &run_id,
                                RunEventKind::RunFailed {
                                    error: err.to_string(),
                                },
                            )
                            .await;
                        } else {
                            tracing::debug!(
                                run_id = %run_id,
                                session_id = %session_id,
                                "run stopped after session was deleted"
                            );
                        }
                    }
                }

                let session_record = store.get_session(&session_id).ok().flatten();
                let latest_title = session_record
                    .as_ref()
                    .map(|s| s.title.clone())
                    .unwrap_or(session_title);

                // Cron runs already notify through their own `notify_policy`; the generic
                // long-run notification would only duplicate it.
                if !is_cron_session(session_record.as_ref()) {
                    maybe_notify_long_run(
                        &state,
                        &profile_cfg,
                        &latest_title,
                        started_at.elapsed(),
                        failed_err.as_deref(),
                    )
                    .await;
                }

                manager.active_runs.write().await.remove(&run_id);
                let mut sessions_map = manager.active_sessions.write().await;
                if sessions_map.get(&key).map(String::as_str) == Some(run_id.as_str()) {
                    sessions_map.remove(&key);
                }
            }
            .instrument(run_span),
        );

        Ok((run, user_msg))
    }
}

#[derive(Default)]
struct PendingToolCall {
    id: String,
    name: String,
    arguments_raw: String,
}

struct RunExecutionSummary {
    status: &'static str,
    turns_count: i64,
    ttft_ms: Option<i64>,
    usage: Option<TokenUsage>,
}

#[allow(clippy::too_many_arguments)]
async fn execute_run(
    manager: &RunManager,
    state: &AppState,
    store: &ProfileStore,
    profile_slug: &str,
    session_id: &str,
    run_id: &str,
    model_name: &str,
    run_source: &str,
    initial_profile_cfg: &ProfileConfig,
    cancel: CancellationToken,
) -> Result<RunExecutionSummary> {
    // Turn = one user message through the final assistant response, so the
    // clock covers every LLM call and tool iteration of this run.
    let run_clock = Instant::now();
    tracing::info!(
        event = "run.started",
        run_id = %run_id,
        session_id = %session_id,
        profile = %profile_slug,
        source = %run_source,
        model = %model_name,
        "run.started"
    );

    emit_event(
        manager,
        store,
        profile_slug,
        session_id,
        run_id,
        RunEventKind::RunStarted {
            model: model_name.to_string(),
        },
    )
    .await?;

    let layout = state.home.profile(profile_slug)?;
    let mut total_usage = TokenUsage::default();
    let mut has_usage = false;
    let mut cancelled = false;
    let mut turns_count: i64 = 0;
    let mut first_ttft_ms: Option<i64> = None;

    for iteration in 0..MAX_TOOL_ITERATIONS {
        if cancel.is_cancelled() {
            cancelled = true;
            break;
        }

        // Reload profile config each turn so agent config_patch / memory / skill changes take effect immediately
        let profile_cfg = ProfileConfig::load_or_create(&layout.config_path())
            .unwrap_or_else(|_| initial_profile_cfg.clone());
        let capture_content = state.config.read().await.observability.otlp.capture_content;
        let provider = resolve_provider(state, &profile_cfg).await?;
        let cron_state = state.clone();
        let cron_trigger = Arc::new(move |slug: String, cron_id: String| {
            let st = cron_state.clone();
            tokio::spawn(async move {
                let _ = st.cron_engine.trigger_now(st.clone(), slug, cron_id).await;
            });
        });

        let session_hook = Arc::new(ServerSessionHook {
            manager: manager.clone(),
            store: store.clone(),
        });

        let mut registry = build_builtin_registry(
            state.home.clone(),
            layout.clone(),
            state.config.clone(),
            profile_cfg.clone(),
            store.clone(),
            Some(state.mcp_manager.clone()),
            Some(cron_trigger),
            Some(session_hook),
        );

        // Attach live MCP server tools (`mcp__<server>__*`)
        if !profile_cfg.mcp_servers.is_empty() {
            let mcp_tools = state
                .mcp_manager
                .tools_for_profile(profile_slug, &profile_cfg.mcp_servers, &profile_cfg.env)
                .await;
            for tool in mcp_tools {
                registry.register(tool);
            }
        }

        let session_meta = store.get_session(session_id)?;
        let mut current_summary = session_meta.as_ref().and_then(|s| s.summary.clone());
        let mut current_through_id = session_meta
            .as_ref()
            .and_then(|s| s.summary_through_message_id.clone());

        let history_records = store.list_messages(session_id)?;
        let active_records = slice_active_history(&history_records, current_through_id.as_deref());
        let active_history: Vec<ChatMessage> = active_records
            .iter()
            .map(MessageRecord::to_chat_message)
            .collect();
        let mut messages = ContextBuilder::new(&layout, &profile_cfg)
            .build_messages_with_summary(current_summary.as_deref(), active_history)?;

        let threshold = profile_cfg.context.compaction_threshold_tokens;
        if threshold > 0
            && estimate_messages_tokens(&messages) >= threshold
            && let Some(split) =
                find_safe_compaction_split(active_records, COMPACTION_KEEP_RECENT_MESSAGES)
        {
            let compact_span = tracing::info_span!(
                "context.compact",
                otel.name = "context.compact",
                profile = %profile_slug,
                session_id = %session_id,
                run_id = %run_id,
                model = %model_name,
                compacted_messages = split,
                summary_chars = tracing::field::Empty,
                duration_ms = tracing::field::Empty,
            );
            let compact_started = Instant::now();
            let compact_result = summarize_messages_with_llm(
                provider.as_ref(),
                model_name,
                session_id,
                current_summary.as_deref(),
                &active_records[..split],
                &cancel,
            )
            .instrument(compact_span.clone())
            .await;
            compact_span.record("duration_ms", compact_started.elapsed().as_millis() as u64);

            match compact_result {
                Ok(new_summary) if !new_summary.trim().is_empty() => {
                    let summary_chars = new_summary.chars().count();
                    compact_span.record("summary_chars", summary_chars);
                    let through_id = active_records[split - 1].id.clone();
                    let _ = store.update_session_summary(session_id, &new_summary, &through_id);
                    let _ = emit_event(
                        manager,
                        store,
                        profile_slug,
                        session_id,
                        run_id,
                        RunEventKind::ContextCompacted {
                            compacted_messages: split,
                            summary_chars,
                        },
                    )
                    .await;
                    current_summary = Some(new_summary);
                    current_through_id = Some(through_id);
                    let remaining_records =
                        slice_active_history(&history_records, current_through_id.as_deref());
                    let remaining_history: Vec<ChatMessage> = remaining_records
                        .iter()
                        .map(MessageRecord::to_chat_message)
                        .collect();
                    messages = ContextBuilder::new(&layout, &profile_cfg)
                        .build_messages_with_summary(
                            current_summary.as_deref(),
                            remaining_history,
                        )?;
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        session_id = %session_id,
                        "auto-compaction failed; continuing turn without compaction"
                    );
                }
            }
        }

        let turn_num = (iteration + 1) as u64;
        let provider_name = profile_cfg.model.provider.clone();
        let prompt_preview = capture_content.then(|| format_last_prompt_preview(&messages));

        let request = ChatRequest {
            model: model_name.to_string(),
            messages,
            tools: registry.definitions(),
            temperature: profile_cfg.model.temperature,
            max_tokens: profile_cfg.model.max_tokens,
            session_id: Some(session_id.to_string()),
        };

        let chat_span = tracing::info_span!(
            "gen_ai.chat",
            otel.name = "gen_ai.chat",
            "gen_ai.operation.name" = "chat",
            "gen_ai.system" = %provider_name,
            "gen_ai.request.model" = %model_name,
            turn = turn_num,
            run_id = %run_id,
            session_id = %session_id,
            profile = %profile_slug,
            "gen_ai.usage.input_tokens" = tracing::field::Empty,
            "gen_ai.usage.output_tokens" = tracing::field::Empty,
            "gen_ai.response.finish_reasons" = tracing::field::Empty,
            ttft_ms = tracing::field::Empty,
            duration_ms = tracing::field::Empty,
            "error.type" = tracing::field::Empty,
        );

        if let Some(ref preview) = prompt_preview {
            chat_span.in_scope(|| {
                tracing::info!(
                    event = "gen_ai.content.prompt",
                    "gen_ai.prompt" = %preview,
                    "gen_ai.content.prompt"
                );
            });
        }

        let turn_started = Instant::now();
        let mut turn_ttft_ms: Option<u64> = None;
        let mut turn_finish_reason: Option<String> = None;
        let mut turn_thinking = String::new();
        let mut turn_text = String::new();
        let mut pending_thinking = String::new();
        let mut pending_text = String::new();
        let mut pending_tool_calls: BTreeMap<usize, PendingToolCall> = BTreeMap::new();
        let mut turn_usage: Option<TokenUsage> = None;

        let turn_stream_result: Result<()> = async {
            let mut stream = tokio::select! {
                _ = cancel.cancelled() => {
                    cancelled = true;
                    return Ok(());
                }
                res = provider.stream_chat(request) => res?,
            };

            let mut flush_tick = tokio::time::interval(DELTA_FLUSH_INTERVAL);
            flush_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                tokio::select! {
                    _ = cancel.cancelled() => {
                        cancelled = true;
                        break;
                    }
                    _ = flush_tick.tick() => {
                        flush_deltas(
                            manager, store, profile_slug, session_id, run_id,
                            &mut pending_thinking, &mut pending_text,
                        ).await?;
                    }
                    maybe_item = stream.next() => {
                        match maybe_item {
                            None => break,
                            Some(Err(err)) => {
                                flush_deltas(
                                    manager, store, profile_slug, session_id, run_id,
                                    &mut pending_thinking, &mut pending_text,
                                ).await?;
                                return Err(err);
                            }
                            Some(Ok(event)) => match event {
                                LlmEvent::ThinkingDelta { delta } => {
                                    if turn_ttft_ms.is_none() {
                                        turn_ttft_ms = Some(turn_started.elapsed().as_millis() as u64);
                                    }
                                    if !pending_text.is_empty() {
                                        flush_deltas(
                                            manager, store, profile_slug, session_id, run_id,
                                            &mut pending_thinking, &mut pending_text,
                                        ).await?;
                                    }
                                    turn_thinking.push_str(&delta);
                                    pending_thinking.push_str(&delta);
                                }
                                LlmEvent::TextDelta { delta } => {
                                    if turn_ttft_ms.is_none() {
                                        turn_ttft_ms = Some(turn_started.elapsed().as_millis() as u64);
                                    }
                                    if !pending_thinking.is_empty() {
                                        flush_deltas(
                                            manager, store, profile_slug, session_id, run_id,
                                            &mut pending_thinking, &mut pending_text,
                                        ).await?;
                                    }
                                    turn_text.push_str(&delta);
                                    pending_text.push_str(&delta);
                                }
                                LlmEvent::ToolCallDelta {
                                    index,
                                    id,
                                    name,
                                    arguments_delta,
                                } => {
                                    if turn_ttft_ms.is_none() {
                                        turn_ttft_ms = Some(turn_started.elapsed().as_millis() as u64);
                                    }
                                    let entry = pending_tool_calls.entry(index).or_default();
                                    if let Some(id_str) = id
                                        && !id_str.is_empty()
                                    {
                                        entry.id = id_str;
                                    }
                                    if let Some(name_str) = name
                                        && !name_str.is_empty()
                                    {
                                        entry.name.push_str(&name_str);
                                    }
                                    entry.arguments_raw.push_str(&arguments_delta);
                                }
                                LlmEvent::Usage(u) => {
                                    turn_usage = Some(u);
                                }
                                LlmEvent::Done { finish_reason } => {
                                    if let Some(reason) = finish_reason {
                                        turn_finish_reason = Some(reason);
                                    }
                                }
                            },
                        }
                    }
                }
            }

            flush_deltas(
                manager,
                store,
                profile_slug,
                session_id,
                run_id,
                &mut pending_thinking,
                &mut pending_text,
            )
            .await?;

            Ok(())
        }
        .instrument(chat_span.clone())
        .await;

        let turn_duration_ms = turn_started.elapsed().as_millis() as u64;
        chat_span.record("duration_ms", turn_duration_ms);
        if let Some(ttft) = turn_ttft_ms {
            chat_span.record("ttft_ms", ttft);
            if first_ttft_ms.is_none() {
                first_ttft_ms = Some(ttft as i64);
            }
        }
        if let Some(ref reason) = turn_finish_reason {
            chat_span.record("gen_ai.response.finish_reasons", reason.as_str());
        }
        if let Some(ref u) = turn_usage {
            chat_span.record("gen_ai.usage.input_tokens", u.prompt_tokens);
            chat_span.record("gen_ai.usage.output_tokens", u.completion_tokens);
        }

        if let Err(err) = turn_stream_result {
            chat_span.record("error.type", "provider_error");
            chat_span.in_scope(|| {
                tracing::warn!(
                    event = "llm.turn.completed",
                    provider = %provider_name,
                    model = %model_name,
                    turn = turn_num,
                    ttft_ms = ?turn_ttft_ms,
                    duration_ms = turn_duration_ms,
                    error = %err,
                    "llm.turn.completed"
                );
            });
            return Err(err);
        }

        if !cancelled {
            turns_count += 1;
        }

        chat_span.in_scope(|| {
            if capture_content && !turn_text.is_empty() {
                let clipped = clip_trace_content(&turn_text, MAX_CAPTURED_CONTENT_CHARS);
                tracing::info!(
                    event = "gen_ai.content.completion",
                    "gen_ai.completion" = %clipped,
                    "gen_ai.content.completion"
                );
            }
            tracing::info!(
                event = "llm.turn.completed",
                provider = %provider_name,
                model = %model_name,
                turn = turn_num,
                ttft_ms = ?turn_ttft_ms,
                duration_ms = turn_duration_ms,
                prompt_tokens = turn_usage.as_ref().map(|u| u.prompt_tokens).unwrap_or(0),
                completion_tokens = turn_usage.as_ref().map(|u| u.completion_tokens).unwrap_or(0),
                total_tokens = turn_usage.as_ref().map(|u| u.total_tokens).unwrap_or(0),
                finish_reason = ?turn_finish_reason,
                "llm.turn.completed"
            );
        });

        if let Some(ref u) = turn_usage {
            has_usage = true;
            total_usage.prompt_tokens += u.prompt_tokens;
            total_usage.completion_tokens += u.completion_tokens;
            total_usage.total_tokens += u.total_tokens;
        }

        let mut assistant_parts = Vec::new();
        if !turn_thinking.is_empty() {
            assistant_parts.push(ContentPart::Thinking {
                text: turn_thinking,
            });
        }
        if !turn_text.is_empty() {
            assistant_parts.push(ContentPart::Text { text: turn_text });
        }

        let mut resolved_tool_calls = Vec::new();
        if !cancelled {
            for (idx, tc) in pending_tool_calls {
                let call_id = if tc.id.is_empty() {
                    format!("call_{iteration}_{idx}")
                } else {
                    tc.id
                };
                let args_val: serde_json::Value = if tc.arguments_raw.trim().is_empty() {
                    serde_json::json!({})
                } else {
                    serde_json::from_str(&tc.arguments_raw)
                        .unwrap_or_else(|_| serde_json::json!({ "_raw": tc.arguments_raw }))
                };
                assistant_parts.push(ContentPart::ToolCall {
                    id: call_id.clone(),
                    name: tc.name.clone(),
                    arguments: args_val.clone(),
                });
                resolved_tool_calls.push((call_id, tc.name, args_val));
            }
        }

        if !assistant_parts.is_empty() {
            let committed = store.insert_message(
                session_id,
                Some(run_id),
                MessageRole::Assistant,
                &assistant_parts,
                turn_usage.as_ref(),
            )?;
            emit_event(
                manager,
                store,
                profile_slug,
                session_id,
                run_id,
                RunEventKind::MessageCommitted {
                    message_id: committed.id,
                    role: MessageRole::Assistant,
                },
            )
            .await?;
        }

        if cancelled || resolved_tool_calls.is_empty() {
            break;
        }

        // Execute requested tool calls and persist MessageRole::Tool results
        let mut tool_result_parts = Vec::new();
        for (call_id, name, args_val) in resolved_tool_calls {
            if cancel.is_cancelled() {
                cancelled = true;
                break;
            }

            let mcp_server = extract_mcp_server(&name).map(str::to_string);
            let tool_span = tracing::info_span!(
                "execute_tool",
                otel.name = "execute_tool",
                "gen_ai.operation.name" = "execute_tool",
                "gen_ai.tool.name" = %name,
                "tool.name" = %name,
                "gen_ai.tool.call.id" = %call_id,
                "mcp.server" = %mcp_server.as_deref().unwrap_or(""),
                run_id = %run_id,
                session_id = %session_id,
                profile = %profile_slug,
                duration_ms = tracing::field::Empty,
                is_error = tracing::field::Empty,
            );

            if capture_content {
                let args_clipped =
                    clip_trace_content(&args_val.to_string(), MAX_CAPTURED_CONTENT_CHARS);
                tool_span.in_scope(|| {
                    tracing::info!(
                        event = "gen_ai.tool.input",
                        tool_arguments = %args_clipped,
                        "gen_ai.tool.input"
                    );
                });
            }

            emit_event(
                manager,
                store,
                profile_slug,
                session_id,
                run_id,
                RunEventKind::ToolStarted {
                    tool_call_id: call_id.clone(),
                    name: name.clone(),
                    arguments: args_val.clone(),
                },
            )
            .await?;

            let tool_started = Instant::now();
            let output = execute_single_tool(
                manager,
                store,
                &registry,
                profile_slug,
                &layout.workspace_dir(),
                session_id,
                run_id,
                &call_id,
                &name,
                args_val,
                cancel.clone(),
            )
            .instrument(tool_span.clone())
            .await;
            let tool_duration_ms = tool_started.elapsed().as_millis() as u64;

            tool_span.record("duration_ms", tool_duration_ms);
            tool_span.record("is_error", output.is_error);
            tool_span.in_scope(|| {
                if capture_content {
                    let out_clipped =
                        clip_trace_content(&output.content, MAX_CAPTURED_CONTENT_CHARS);
                    tracing::info!(
                        event = "gen_ai.tool.output",
                        tool_output = %out_clipped,
                        "gen_ai.tool.output"
                    );
                }
                tracing::info!(
                    event = "tool.executed",
                    tool_name = %name,
                    mcp_server = ?mcp_server,
                    tool_call_id = %call_id,
                    duration_ms = tool_duration_ms,
                    is_error = output.is_error,
                    "tool.executed"
                );
            });

            // If the tool deleted the active session itself, stop cleanly without writing
            // further messages or events against the removed row.
            if store.get_session(session_id)?.is_none() {
                return Ok(RunExecutionSummary {
                    status: "completed",
                    turns_count,
                    ttft_ms: first_ttft_ms,
                    usage: has_usage.then_some(total_usage),
                });
            }

            let _ = store.record_tool_execution(
                run_id,
                session_id,
                &call_id,
                &name,
                mcp_server.as_deref(),
                tool_duration_ms as i64,
                output.is_error,
            );

            emit_event(
                manager,
                store,
                profile_slug,
                session_id,
                run_id,
                RunEventKind::ToolFinished {
                    tool_call_id: call_id.clone(),
                    content: output.content.clone(),
                    is_error: output.is_error,
                    duration_ms: Some(tool_duration_ms),
                },
            )
            .await?;

            tool_result_parts.push(ContentPart::ToolResult {
                tool_call_id: call_id,
                content: output.content,
                is_error: output.is_error,
            });
        }

        if !tool_result_parts.is_empty() {
            let tool_msg = store.insert_message(
                session_id,
                Some(run_id),
                MessageRole::Tool,
                &tool_result_parts,
                None,
            )?;
            emit_event(
                manager,
                store,
                profile_slug,
                session_id,
                run_id,
                RunEventKind::MessageCommitted {
                    message_id: tool_msg.id,
                    role: MessageRole::Tool,
                },
            )
            .await?;
        }

        if cancelled {
            break;
        }
    }

    if store.get_session(session_id)?.is_none() {
        return Ok(RunExecutionSummary {
            status: "completed",
            turns_count,
            ttft_ms: first_ttft_ms,
            usage: has_usage.then_some(total_usage),
        });
    }

    let final_usage = has_usage.then_some(total_usage);
    let run_duration_ms = run_clock.elapsed().as_millis() as u64;
    if cancelled {
        store.finish_run_with_metrics(
            run_id,
            "cancelled",
            None,
            final_usage.as_ref(),
            first_ttft_ms,
            turns_count,
            Some(run_duration_ms as i64),
        )?;
        emit_event(
            manager,
            store,
            profile_slug,
            session_id,
            run_id,
            RunEventKind::RunCancelled,
        )
        .await?;
        Ok(RunExecutionSummary {
            status: "cancelled",
            turns_count,
            ttft_ms: first_ttft_ms,
            usage: final_usage,
        })
    } else {
        store.finish_run_with_metrics(
            run_id,
            "completed",
            None,
            final_usage.as_ref(),
            first_ttft_ms,
            turns_count,
            Some(run_duration_ms as i64),
        )?;
        emit_event(
            manager,
            store,
            profile_slug,
            session_id,
            run_id,
            RunEventKind::RunCompleted {
                usage: final_usage.clone(),
                duration_ms: Some(run_duration_ms),
            },
        )
        .await?;
        Ok(RunExecutionSummary {
            status: "completed",
            turns_count,
            ttft_ms: first_ttft_ms,
            usage: final_usage,
        })
    }
}

fn format_last_prompt_preview(messages: &[ChatMessage]) -> String {
    let last_text = messages
        .iter()
        .rev()
        .find(|m| matches!(m.role, MessageRole::User | MessageRole::Tool))
        .map(|m| {
            m.parts
                .iter()
                .filter_map(|p| match p {
                    ContentPart::Text { text } => Some(text.as_str()),
                    ContentPart::ToolResult { content, .. } => Some(content.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    clip_trace_content(&last_text, MAX_CAPTURED_CONTENT_CHARS)
}

#[allow(clippy::too_many_arguments)]
async fn execute_single_tool(
    manager: &RunManager,
    store: &ProfileStore,
    registry: &zhermex_tools::ToolRegistry,
    profile_slug: &str,
    workspace_dir: &std::path::Path,
    session_id: &str,
    run_id: &str,
    call_id: &str,
    name: &str,
    args: serde_json::Value,
    cancel: CancellationToken,
) -> ToolOutput {
    let Some(tool) = registry.get(name) else {
        return ToolOutput {
            content: format!("Unknown tool '{name}'."),
            is_error: true,
        };
    };

    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let mgr_clone = manager.clone();
    let store_clone = store.clone();
    let slug_owned = profile_slug.to_string();
    let sid_owned = session_id.to_string();
    let rid_owned = run_id.to_string();
    let cid_owned = call_id.to_string();

    let output_pump = tokio::spawn(async move {
        let mut buf = String::new();
        let mut tick = tokio::time::interval(TOOL_OUTPUT_FLUSH_INTERVAL);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                _ = tick.tick() => {
                    if !buf.is_empty() {
                        let chunk = std::mem::take(&mut buf);
                        let _ = emit_event(
                            &mgr_clone,
                            &store_clone,
                            &slug_owned,
                            &sid_owned,
                            &rid_owned,
                            RunEventKind::ToolOutput {
                                tool_call_id: cid_owned.clone(),
                                chunk,
                            },
                        ).await;
                    }
                }
                maybe = rx.recv() => {
                    match maybe {
                        Some(chunk) => buf.push_str(&chunk),
                        None => break,
                    }
                }
            }
        }

        if !buf.is_empty() {
            let _ = emit_event(
                &mgr_clone,
                &store_clone,
                &slug_owned,
                &sid_owned,
                &rid_owned,
                RunEventKind::ToolOutput {
                    tool_call_id: cid_owned,
                    chunk: buf,
                },
            )
            .await;
        }
    });

    let ctx = ToolContext {
        profile_slug: profile_slug.to_string(),
        workspace_dir: workspace_dir.to_path_buf(),
        session_id: Some(session_id.to_string()),
        run_id: Some(run_id.to_string()),
        cancel,
        on_output: Some(Arc::new(move |chunk| {
            let _ = tx.send(chunk);
        })),
    };

    let result = match tool.execute(&ctx, args).await {
        Ok(out) => out,
        Err(err) => ToolOutput {
            content: format!("Tool '{name}' error: {err}"),
            is_error: true,
        },
    };

    drop(ctx);
    let _ = output_pump.await;
    result
}

/// Cron-backed sessions have their own notification policy, so the generic
/// long-run notification must not fire a second time for them.
fn is_cron_session(session: Option<&SessionRecord>) -> bool {
    session.is_some_and(|s| s.source == "cron" || s.cron_id.is_some())
}

async fn maybe_notify_long_run(
    state: &AppState,
    profile_cfg: &ProfileConfig,
    session_title: &str,
    elapsed: Duration,
    error: Option<&str>,
) {
    let Some(threshold_secs) = profile_cfg.notifications.on_long_run_secs else {
        return;
    };
    if elapsed.as_secs() < threshold_secs {
        return;
    }

    let Some(ref notifier_name) = profile_cfg.notifications.default_notifier else {
        return;
    };
    let notifier_cfg = {
        let global = state.config.read().await;
        global.notifiers.get(notifier_name).cloned()
    };
    let Some(cfg) = notifier_cfg else {
        return;
    };

    let Ok(notifier) = build_notifier(&cfg) else {
        return;
    };

    let msg = if let Some(err) = error {
        Notification {
            title: format!("Zhermex failed: {session_title}"),
            body: err.chars().take(240).collect(),
            url: None,
            group: Some("Zhermex".to_string()),
        }
    } else {
        Notification {
            title: format!("Zhermex finished: {session_title}"),
            body: format!("Completed in {}s", elapsed.as_secs()),
            url: None,
            group: Some("Zhermex".to_string()),
        }
    };

    if let Err(e) = notifier.send(msg).await {
        tracing::warn!(error = %e, notifier = %notifier_name, "failed to send long-run notification");
    }
}

async fn flush_deltas(
    manager: &RunManager,
    store: &ProfileStore,
    profile_slug: &str,
    session_id: &str,
    run_id: &str,
    pending_thinking: &mut String,
    pending_text: &mut String,
) -> Result<()> {
    if !pending_thinking.is_empty() {
        let delta = std::mem::take(pending_thinking);
        emit_event(
            manager,
            store,
            profile_slug,
            session_id,
            run_id,
            RunEventKind::ThinkingDelta { delta },
        )
        .await?;
    }
    if !pending_text.is_empty() {
        let delta = std::mem::take(pending_text);
        emit_event(
            manager,
            store,
            profile_slug,
            session_id,
            run_id,
            RunEventKind::TextDelta { delta },
        )
        .await?;
    }
    Ok(())
}

async fn emit_event(
    manager: &RunManager,
    store: &ProfileStore,
    profile_slug: &str,
    session_id: &str,
    run_id: &str,
    kind: RunEventKind,
) -> Result<SessionEvent> {
    let event = store.append_session_event(run_id, session_id, kind)?;
    let tx = manager.sender(profile_slug, session_id).await;
    let _ = tx.send(event.clone());
    Ok(event)
}

async fn broadcast_ephemeral_event(
    manager: &RunManager,
    store: &ProfileStore,
    profile_slug: &str,
    session_id: &str,
    run_id: &str,
    kind: RunEventKind,
) {
    let next_seq = store.latest_session_seq(session_id).unwrap_or(0) + 1;
    let event = SessionEvent {
        seq: next_seq,
        run_id: run_id.to_string(),
        session_id: session_id.to_string(),
        timestamp: Utc::now().to_rfc3339(),
        kind,
    };
    let tx = manager.sender(profile_slug, session_id).await;
    let _ = tx.send(event);
}

struct ServerSessionHook {
    manager: RunManager,
    store: ProfileStore,
}

#[async_trait]
impl SessionLifecycleHook for ServerSessionHook {
    async fn on_session_updated(
        &self,
        profile_slug: &str,
        current_session_id: Option<&str>,
        run_id: Option<&str>,
        target_session_id: &str,
        title: Option<String>,
        archived: Option<bool>,
        model_override: Option<Option<String>>,
    ) {
        let kind = RunEventKind::SessionUpdated {
            target_session_id: target_session_id.to_string(),
            title,
            archived,
            model_override,
        };
        if let (Some(cur_sid), Some(rid)) = (current_session_id, run_id) {
            let _ = emit_event(
                &self.manager,
                &self.store,
                profile_slug,
                cur_sid,
                rid,
                kind.clone(),
            )
            .await;
        }
        if current_session_id != Some(target_session_id) {
            broadcast_ephemeral_event(
                &self.manager,
                &self.store,
                profile_slug,
                target_session_id,
                run_id.unwrap_or(""),
                kind,
            )
            .await;
        }
    }

    async fn before_session_deleted(
        &self,
        profile_slug: &str,
        current_session_id: Option<&str>,
        run_id: Option<&str>,
        target_session_id: &str,
        is_current: bool,
    ) {
        let kind = RunEventKind::SessionDeleted {
            target_session_id: target_session_id.to_string(),
        };
        if is_current {
            broadcast_ephemeral_event(
                &self.manager,
                &self.store,
                profile_slug,
                target_session_id,
                run_id.unwrap_or(""),
                kind,
            )
            .await;
        } else {
            if let (Some(cur_sid), Some(rid)) = (current_session_id, run_id) {
                let _ = emit_event(
                    &self.manager,
                    &self.store,
                    profile_slug,
                    cur_sid,
                    rid,
                    kind.clone(),
                )
                .await;
            }
            broadcast_ephemeral_event(
                &self.manager,
                &self.store,
                profile_slug,
                target_session_id,
                run_id.unwrap_or(""),
                kind,
            )
            .await;
        }
        self.manager
            .cancel_session(profile_slug, target_session_id)
            .await;
    }
}

#[allow(clippy::too_many_arguments)]
async fn auto_rename_session_in_background(
    manager: RunManager,
    state: AppState,
    store: ProfileStore,
    profile_slug: String,
    session_id: String,
    run_id: String,
    model_name: String,
    profile_cfg: ProfileConfig,
    first_user_text: String,
    placeholder_title: String,
) {
    let provider = match resolve_provider(&state, &profile_cfg).await {
        Ok(p) => p,
        Err(err) => {
            tracing::warn!(
                session_id = %session_id,
                error = %err,
                "skipping parallel auto-rename: failed to resolve provider"
            );
            return;
        }
    };

    let generated = match tokio::time::timeout(
        AUTO_TITLE_TIMEOUT,
        generate_session_title_with_llm(
            provider.as_ref(),
            &model_name,
            &session_id,
            &first_user_text,
        ),
    )
    .await
    {
        Ok(Ok(raw)) => sanitize_generated_title(&raw),
        Ok(Err(err)) => {
            tracing::warn!(
                session_id = %session_id,
                error = %err,
                "parallel auto-rename LLM call failed; keeping fallback title"
            );
            return;
        }
        Err(_) => {
            tracing::warn!(
                session_id = %session_id,
                "parallel auto-rename timed out; keeping fallback title"
            );
            return;
        }
    };

    if generated.is_empty() || generated == placeholder_title {
        if generated.is_empty() {
            tracing::warn!(
                session_id = %session_id,
                "parallel auto-rename returned empty title; keeping fallback title"
            );
        }
        return;
    }

    // Never overwrite a manual user rename or an explicit agent rename that happened
    // while title generation was in flight.
    let Ok(Some(current)) = store.get_session(&session_id) else {
        return;
    };
    if current.title != placeholder_title && current.title != "New chat" {
        return;
    }

    if let Ok(Some(updated)) = store.update_session(&session_id, Some(&generated), None, None) {
        let _ = emit_event(
            &manager,
            &store,
            &profile_slug,
            &session_id,
            &run_id,
            RunEventKind::SessionUpdated {
                target_session_id: session_id.clone(),
                title: Some(updated.title),
                archived: None,
                model_override: None,
            },
        )
        .await;
    }
}

async fn generate_session_title_with_llm(
    provider: &dyn LlmProvider,
    model_name: &str,
    session_id: &str,
    first_user_text: &str,
) -> Result<String> {
    let clipped_prompt: String = first_user_text.chars().take(1500).collect();
    let req = ChatRequest {
        model: model_name.to_string(),
        messages: vec![
            ChatMessage {
                role: MessageRole::System,
                parts: vec![ContentPart::Text {
                    text: "You generate short, descriptive thread titles. Reply with ONLY the title (3 to 6 words, max 50 characters) in the same language as the user's message. No quotes, no markdown, no prefixes, no trailing punctuation.".to_string(),
                }],
            },
            ChatMessage {
                role: MessageRole::User,
                parts: vec![ContentPart::Text {
                    text: clipped_prompt,
                }],
            },
        ],
        tools: Vec::new(),
        temperature: Some(0.2),
        // No max_tokens: reasoning models spend the whole budget on hidden reasoning
        // tokens and never emit the title (visible text stays empty).
        max_tokens: None,
        session_id: Some(session_id.to_string()),
    };

    let mut stream = provider.stream_chat(req).await?;
    let mut title = String::new();
    while let Some(item) = stream.next().await {
        match item {
            Ok(LlmEvent::TextDelta { delta }) => {
                title.push_str(&delta);
                if title.len() > 256 {
                    break;
                }
            }
            Ok(_) => {}
            Err(err) => return Err(err),
        }
    }
    Ok(title)
}

pub(crate) fn sanitize_generated_title(raw: &str) -> String {
    // Strip optional `<think>...</think>` blocks if a reasoning model emits them in text.
    let without_think = if let Some(end_idx) = raw.find("</think>") {
        &raw[end_idx + "</think>".len()..]
    } else {
        raw
    };

    let mut line = without_think
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_string();

    // Strip leading markdown heading / bullet markers.
    while let Some(rest) = line
        .strip_prefix('#')
        .or_else(|| line.strip_prefix("- "))
        .or_else(|| line.strip_prefix("* "))
    {
        line = rest.trim_start().to_string();
    }

    // Strip optional "Title:" / "Titre:" prefix.
    for prefix in ["title:", "titre:"] {
        if line.len() > prefix.len()
            && line
                .get(..prefix.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
        {
            line = line[prefix.len()..].trim().to_string();
            break;
        }
    }

    // Strip surrounding quotes / backticks / bold wrappers.
    loop {
        let trimmed = line
            .trim()
            .trim_matches(|c| matches!(c, '"' | '\'' | '`' | '*' | '«' | '»' | '“' | '”'))
            .trim()
            .to_string();
        if trimmed == line {
            break;
        }
        line = trimmed;
    }

    let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned = collapsed
        .trim_end_matches(['.', ':', ';'])
        .trim()
        .to_string();

    if cleaned.chars().count() <= AUTO_TITLE_MAX_CHARS {
        cleaned
    } else {
        cleaned
            .chars()
            .take(AUTO_TITLE_MAX_CHARS)
            .collect::<String>()
            .trim_end()
            .to_string()
    }
}

async fn resolve_provider(
    state: &AppState,
    profile_cfg: &ProfileConfig,
) -> Result<Arc<dyn LlmProvider>> {
    if let Some(override_provider) = state.provider_override() {
        return Ok(override_provider);
    }

    let global_cfg = state.config.read().await;
    let provider_name = &profile_cfg.model.provider;
    let provider_cfg = global_cfg.providers.get(provider_name).ok_or_else(|| {
        ZhermexError::Config(format!(
            "provider '{provider_name}' is not configured in config.yaml"
        ))
    })?;

    zhermex_providers::build_provider(provider_cfg)
}

fn derive_session_title(first_message: &str) -> String {
    let single_line = first_message
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
        .trim();
    let max_chars = 52;
    if single_line.chars().count() <= max_chars {
        single_line.to_string()
    } else {
        let truncated: String = single_line.chars().take(max_chars).collect();
        format!("{}...", truncated.trim_end())
    }
}

#[derive(Debug, Clone)]
pub struct CompactionOutcome {
    pub compacted: bool,
    pub compacted_messages: usize,
    pub summary: Option<String>,
    pub summary_through_message_id: Option<String>,
}

/// Manually compacts older messages of a session into its persisted structured summary.
pub async fn compact_session_now(
    state: &AppState,
    profile_slug: &str,
    session_id: &str,
) -> Result<CompactionOutcome> {
    if state
        .run_manager
        .is_session_running(profile_slug, session_id)
        .await
    {
        return Err(ZhermexError::Conflict(
            "cannot compact while a run is active on this session".to_string(),
        ));
    }

    let store = state.profile_store(profile_slug).await?;
    let session = store
        .get_session(session_id)?
        .ok_or_else(|| ZhermexError::NotFound(format!("session '{session_id}' not found")))?;

    let history_records = store.list_messages(session_id)?;
    let active_records = slice_active_history(
        &history_records,
        session.summary_through_message_id.as_deref(),
    );

    let Some(split) = find_safe_compaction_split(active_records, COMPACTION_KEEP_RECENT_MESSAGES)
    else {
        return Ok(CompactionOutcome {
            compacted: false,
            compacted_messages: 0,
            summary: session.summary,
            summary_through_message_id: session.summary_through_message_id,
        });
    };

    let layout = state.home.profile(profile_slug)?;
    let profile_cfg = ProfileConfig::load_or_create(&layout.config_path())?;
    let provider = resolve_provider(state, &profile_cfg).await?;
    let model_name = session
        .model_override
        .clone()
        .unwrap_or_else(|| profile_cfg.model.name.clone());

    let cancel = CancellationToken::new();
    let compact_span = tracing::info_span!(
        "context.compact",
        otel.name = "context.compact",
        profile = %profile_slug,
        session_id = %session_id,
        model = %model_name,
        compacted_messages = split,
        summary_chars = tracing::field::Empty,
        duration_ms = tracing::field::Empty,
    );
    let compact_started = Instant::now();
    let new_summary = summarize_messages_with_llm(
        provider.as_ref(),
        &model_name,
        session_id,
        session.summary.as_deref(),
        &active_records[..split],
        &cancel,
    )
    .instrument(compact_span.clone())
    .await?;
    compact_span.record("duration_ms", compact_started.elapsed().as_millis() as u64);
    compact_span.record("summary_chars", new_summary.chars().count());

    let through_id = active_records[split - 1].id.clone();
    store.update_session_summary(session_id, &new_summary, &through_id)?;

    Ok(CompactionOutcome {
        compacted: true,
        compacted_messages: split,
        summary: Some(new_summary),
        summary_through_message_id: Some(through_id),
    })
}

pub(crate) fn slice_active_history<'a>(
    records: &'a [MessageRecord],
    through_id: Option<&str>,
) -> &'a [MessageRecord] {
    if let Some(id) = through_id
        && let Some(pos) = records.iter().position(|m| m.id == id)
    {
        return &records[pos + 1..];
    }
    records
}

pub(crate) fn find_safe_compaction_split(
    active: &[MessageRecord],
    keep_recent: usize,
) -> Option<usize> {
    if active.len() <= keep_recent {
        return None;
    }
    let mut split = active.len().saturating_sub(keep_recent);
    // Avoid starting the kept tail with orphaned Tool result messages.
    while split > 0 && active[split].role == MessageRole::Tool {
        split -= 1;
    }
    if split < 2 { None } else { Some(split) }
}

pub(crate) fn estimate_messages_tokens(messages: &[ChatMessage]) -> usize {
    messages.iter().map(estimate_message_tokens).sum()
}

fn estimate_message_tokens(msg: &ChatMessage) -> usize {
    let mut tokens = 4usize;
    for part in &msg.parts {
        tokens += match part {
            ContentPart::Text { text } | ContentPart::Thinking { text } => text.len() / 4 + 2,
            ContentPart::ToolResult { content, .. } => content.len() / 4 + 4,
            ContentPart::ToolCall {
                name, arguments, ..
            } => (name.len() + arguments.to_string().len()) / 4 + 8,
            ContentPart::ImageUrl { .. } => 1000,
        };
    }
    tokens
}

async fn summarize_messages_with_llm(
    provider: &dyn LlmProvider,
    model_name: &str,
    session_id: &str,
    previous_summary: Option<&str>,
    records: &[MessageRecord],
    cancel: &CancellationToken,
) -> Result<String> {
    let mut transcript = String::new();
    if let Some(prev) = previous_summary.map(str::trim).filter(|s| !s.is_empty()) {
        transcript.push_str("Previous summary:\n");
        transcript.push_str(prev);
        transcript.push_str("\n\nNew turns to fold into the summary:\n");
    }

    for rec in records {
        let role_label = match rec.role {
            MessageRole::System => "SYSTEM",
            MessageRole::User => "USER",
            MessageRole::Assistant => "ASSISTANT",
            MessageRole::Tool => "TOOL",
        };
        let mut snippet = String::new();
        for part in &rec.parts {
            match part {
                ContentPart::Text { text } => {
                    if !snippet.is_empty() {
                        snippet.push('\n');
                    }
                    snippet.push_str(text.trim());
                }
                ContentPart::ToolCall {
                    name, arguments, ..
                } => {
                    if !snippet.is_empty() {
                        snippet.push('\n');
                    }
                    let args_str = arguments.to_string();
                    let args_clip: String = args_str.chars().take(400).collect();
                    snippet.push_str(&format!("[tool_call {name}({args_clip})]"));
                }
                ContentPart::ToolResult {
                    content, is_error, ..
                } => {
                    if !snippet.is_empty() {
                        snippet.push('\n');
                    }
                    let clipped: String = content.chars().take(2000).collect();
                    let status = if *is_error { "error" } else { "ok" };
                    snippet.push_str(&format!("[tool_result ({status}): {clipped}]"));
                }
                ContentPart::ImageUrl { .. } => {
                    if !snippet.is_empty() {
                        snippet.push('\n');
                    }
                    snippet.push_str("[image attachment]");
                }
                ContentPart::Thinking { .. } => {}
            }
        }
        if !snippet.is_empty() {
            let clipped_turn: String = snippet.chars().take(4000).collect();
            transcript.push_str(&format!("{role_label}: {clipped_turn}\n\n"));
        }
    }

    let req = ChatRequest {
        model: model_name.to_string(),
        messages: vec![
            ChatMessage {
                role: MessageRole::System,
                parts: vec![ContentPart::Text {
                    text: "You are a precise conversation compactor. Summarize the conversation history into a concise, structured Markdown summary covering: (1) User goals & decisions, (2) Key facts, files, commands, and URLs, (3) Important tool outputs/results, (4) Open questions or next steps. Preserve exact identifiers, paths, and numbers. Be concise.".to_string(),
                }],
            },
            ChatMessage {
                role: MessageRole::User,
                parts: vec![ContentPart::Text { text: transcript }],
            },
        ],
        tools: Vec::new(),
        temperature: Some(0.2),
        // No max_tokens: reasoning models spend the whole budget on hidden reasoning
        // tokens and never emit the summary.
        max_tokens: None,
        session_id: Some(session_id.to_string()),
    };

    let mut stream = tokio::select! {
        _ = cancel.cancelled() => {
            return Err(ZhermexError::Provider("compaction cancelled".to_string()));
        }
        res = provider.stream_chat(req) => res?,
    };

    let mut summary = String::new();
    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                return Err(ZhermexError::Provider("compaction cancelled".to_string()));
            }
            item = stream.next() => match item {
                None => break,
                Some(Ok(LlmEvent::TextDelta { delta })) => {
                    summary.push_str(&delta);
                    // Guard against a runaway summary inflating the very context we compact.
                    if summary.len() > 16_000 {
                        break;
                    }
                }
                Some(Ok(_)) => {}
                Some(Err(err)) => return Err(err),
            }
        }
    }

    Ok(summary.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_generated_titles_cleanly() {
        assert_eq!(
            sanitize_generated_title("\"Rust Async Thread Management.\""),
            "Rust Async Thread Management"
        );
        assert_eq!(
            sanitize_generated_title(
                "<think>reasoning</think>\nTitle: **Mermaid Rendering Setup**"
            ),
            "Mermaid Rendering Setup"
        );
        assert_eq!(
            sanitize_generated_title("# « Configuration Docker Multi-Arch »\nExtra line"),
            "Configuration Docker Multi-Arch"
        );
        assert_eq!(sanitize_generated_title("   \n  "), "");
    }

    fn session(source: &str, cron_id: Option<&str>) -> SessionRecord {
        SessionRecord {
            id: "s".to_string(),
            title: "t".to_string(),
            source: source.to_string(),
            cron_id: cron_id.map(str::to_string),
            model_override: None,
            archived: false,
            summary: None,
            summary_through_message_id: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn cron_sessions_skip_the_long_run_notification() {
        assert!(is_cron_session(Some(&session("cron", Some("c1")))));
        assert!(is_cron_session(Some(&session("cron", None))));
        assert!(!is_cron_session(Some(&session("web", None))));
        assert!(!is_cron_session(None));
    }
}
