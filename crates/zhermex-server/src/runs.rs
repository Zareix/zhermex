use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use tokio::sync::{RwLock, broadcast};
use tokio_util::sync::CancellationToken;
use zhermex_core::config::ProfileConfig;
use zhermex_core::context::ContextBuilder;
use zhermex_core::events::{RunEventKind, SessionEvent};
use zhermex_core::traits::{
    ChatRequest, ContentPart, LlmEvent, LlmProvider, MessageRole, TokenUsage,
};
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::{MessageRecord, ProfileStore, RunRecord};

use crate::state::AppState;

const BROADCAST_CAPACITY: usize = 512;
const DELTA_FLUSH_INTERVAL: Duration = Duration::from_millis(50);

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

        let user_msg = store.insert_message(&session_id, None, MessageRole::User, &parts, None)?;

        // Auto-title brand new sessions from the first user prompt
        if session.title == "New chat"
            && let Some(first_text) = parts.iter().find_map(|p| match p {
                ContentPart::Text { text } => Some(text.as_str()),
                _ => None,
            })
        {
            let generated = derive_session_title(first_text);
            if !generated.is_empty() {
                let _ = store.update_session(&session_id, Some(&generated), None, None);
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

        let manager = self.clone();
        let run_id = run.id.clone();
        let run_model = model_name.clone();
        tokio::spawn(async move {
            let outcome = execute_run(
                &manager,
                &state,
                &store,
                &profile_slug,
                &session_id,
                &run_id,
                &run_model,
                &profile_cfg,
                cancel,
            )
            .await;

            if let Err(err) = outcome {
                tracing::error!(run_id = %run_id, error = %err, "agent run failed unexpectedly");
                let _ = store.finish_run(&run_id, "failed", Some(&err.to_string()), None);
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
            }

            manager.active_runs.write().await.remove(&run_id);
            let mut sessions_map = manager.active_sessions.write().await;
            if sessions_map.get(&key).map(String::as_str) == Some(run_id.as_str()) {
                sessions_map.remove(&key);
            }
        });

        Ok((run, user_msg))
    }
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
    profile_cfg: &ProfileConfig,
    cancel: CancellationToken,
) -> Result<()> {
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

    let provider = resolve_provider(state, profile_cfg).await?;
    let layout = state.home.profile(profile_slug)?;
    let history_records = store.list_messages(session_id)?;
    let history = history_records
        .iter()
        .map(MessageRecord::to_chat_message)
        .collect();
    let messages = ContextBuilder::new(&layout, profile_cfg).build_messages(history)?;

    let request = ChatRequest {
        model: model_name.to_string(),
        messages,
        tools: Vec::new(), // Tool execution loop wires in Phase 2
        temperature: profile_cfg.model.temperature,
        max_tokens: profile_cfg.model.max_tokens,
        session_id: Some(session_id.to_string()),
    };

    let mut stream = tokio::select! {
        _ = cancel.cancelled() => {
            store.finish_run(run_id, "cancelled", None, None)?;
            emit_event(manager, store, profile_slug, session_id, run_id, RunEventKind::RunCancelled).await?;
            return Ok(());
        }
        res = provider.stream_chat(request) => res?,
    };

    let mut full_thinking = String::new();
    let mut full_text = String::new();
    let mut pending_thinking = String::new();
    let mut pending_text = String::new();
    let mut usage: Option<TokenUsage> = None;
    let mut flush_tick = tokio::time::interval(DELTA_FLUSH_INTERVAL);
    flush_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let mut cancelled = false;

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
                            if !pending_text.is_empty() {
                                flush_deltas(
                                    manager, store, profile_slug, session_id, run_id,
                                    &mut pending_thinking, &mut pending_text,
                                ).await?;
                            }
                            full_thinking.push_str(&delta);
                            pending_thinking.push_str(&delta);
                        }
                        LlmEvent::TextDelta { delta } => {
                            if !pending_thinking.is_empty() {
                                flush_deltas(
                                    manager, store, profile_slug, session_id, run_id,
                                    &mut pending_thinking, &mut pending_text,
                                ).await?;
                            }
                            full_text.push_str(&delta);
                            pending_text.push_str(&delta);
                        }
                        LlmEvent::ToolCallDelta { .. } => {
                            // Handled in Phase 2 tool-calling loop
                        }
                        LlmEvent::Usage(u) => {
                            usage = Some(u);
                        }
                        LlmEvent::Done { .. } => {}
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

    let mut parts = Vec::new();
    if !full_thinking.is_empty() {
        parts.push(ContentPart::Thinking {
            text: full_thinking,
        });
    }
    if !full_text.is_empty() {
        parts.push(ContentPart::Text { text: full_text });
    }

    if !parts.is_empty() {
        let committed = store.insert_message(
            session_id,
            Some(run_id),
            MessageRole::Assistant,
            &parts,
            usage.as_ref(),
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

    if cancelled {
        store.finish_run(run_id, "cancelled", None, usage.as_ref())?;
        emit_event(
            manager,
            store,
            profile_slug,
            session_id,
            run_id,
            RunEventKind::RunCancelled,
        )
        .await?;
    } else {
        store.finish_run(run_id, "completed", None, usage.as_ref())?;
        emit_event(
            manager,
            store,
            profile_slug,
            session_id,
            run_id,
            RunEventKind::RunCompleted { usage },
        )
        .await?;
    }

    Ok(())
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
