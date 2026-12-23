use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use chrono::Utc;
use futures::StreamExt;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::{RwLock, broadcast, mpsc};
use tokio_util::sync::CancellationToken;
use tracing::Instrument;
use utoipa::ToSchema;
use uuid::Uuid;
use zhermex_core::config::{
    GlobalConfig, NotifierKind, ProfileConfig, SecretsProviderKind, UploadsConfig,
};
use zhermex_core::context::{ContextBuilder, PreloadedSkill};
use zhermex_core::events::{RunEventKind, SessionEvent};
use zhermex_core::profile::ProfileLayout;
use zhermex_core::secrets::{PendingSecretRequest, RunSecretBroker, SecretProvider};
use zhermex_core::traits::{
    ChatMessage, ChatRequest, ContentPart, LlmEvent, LlmProvider, MessageRole, Notification,
    TokenUsage, ToolContext, ToolDefinition, ToolOutput,
};
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::{
    ApnsEnvironment, MessageRecord, ProfileAvatar, ProfileStore, RunRecord,
    SessionCompactionRecord, SessionRecord,
};
use zhermex_tools::apns::{
    LiveActivityAlert, LiveActivityPhase, LiveActivityPushEvent, ResolvedApnsConfig,
    RunActivityAttributes, RunActivityContentState, build_live_activity_payload,
    send_live_activity_push,
};
use zhermex_tools::build_builtin_registry;
use zhermex_tools::secrets::{
    SecretEventHook, SecretRuntime, build_secret_provider, redact_tool_arguments,
    resolve_notifier_config_secrets, resolve_profile_config_secrets,
    resolve_provider_config_secrets,
};
use zhermex_tools::sessions::SessionLifecycleHook;
use zhermex_tools::skills::{MAX_PRELOADED_SKILLS_TOTAL_BYTES, resolve_preloaded_skills};

use crate::state::AppState;
use crate::telemetry::{MAX_CAPTURED_CONTENT_CHARS, clip_trace_content, extract_mcp_server};

#[derive(Debug, Clone, Default)]
pub struct RunTraceContext {
    pub request_id: Option<String>,
    pub user_id: Option<String>,
}

const BROADCAST_CAPACITY: usize = 128;
const DELTA_FLUSH_INTERVAL: Duration = Duration::from_millis(50);
const TOOL_OUTPUT_FLUSH_INTERVAL: Duration = Duration::from_millis(80);
const MAX_TOOL_ITERATIONS: usize = 50;
const COMPACTION_KEEP_RECENT_MESSAGES: usize = 6;
const AUTO_TITLE_TIMEOUT: Duration = Duration::from_secs(20);
const AUTO_TITLE_MAX_CHARS: usize = 60;
const LIVE_ACTIVITY_DISMISSAL_DELAY_SECS: i64 = 300;
const LIVE_ACTIVITY_MAX_TITLE_CHARS: usize = 80;
const LIVE_ACTIVITY_MAX_TOOL_CHARS: usize = 64;

type SessionKey = (String, String); // (profile_slug, session_id)
type SecretBrokerMap = HashMap<String, (String, Arc<RunSecretBroker>)>;

/// A steer request accepted by the API: the message id is pre-generated so the
/// endpoint can return it, persistence happens at the next run boundary.
#[derive(Debug)]
struct SteerRequest {
    message_id: String,
    parts: Vec<ContentPart>,
    preloaded_skills: Vec<PreloadedSkill>,
}

/// What the agent is currently doing in an active run, surfaced in the sessions
/// list for the UI status indicator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RunActivity {
    Thinking,
    Searching,
    Working,
    Responding,
    Compacting,
}

/// Compaction limit: a percentage of the model's context window when
/// `compaction_percent` is set, else the fixed `compaction_threshold_tokens`.
async fn resolve_compaction_threshold(
    profile_cfg: &ProfileConfig,
    provider: &dyn LlmProvider,
    model_name: &str,
) -> usize {
    let ctx = &profile_cfg.context;
    if let Some(pct) = ctx.compaction_percent
        && (1..=100).contains(&pct)
    {
        let window = match ctx.context_window_tokens {
            Some(w) => Some(w as u64),
            // shortcut: provider /models call (5-min cache) per threshold check
            // in percent mode; falls back to the fixed threshold on failure.
            None => provider.list_models().await.ok().and_then(|models| {
                models
                    .into_iter()
                    .find(|m| m.id == model_name)
                    .and_then(|m| m.context_window)
            }),
        };
        if let Some(window) = window {
            return ((window as usize).saturating_mul(pct as usize) / 100).max(1);
        }
    }
    ctx.compaction_threshold_tokens.unwrap_or(100_000)
}

fn activity_of(kind: &RunEventKind) -> Option<RunActivity> {
    match kind {
        RunEventKind::ThinkingDelta { .. } => Some(RunActivity::Thinking),
        RunEventKind::TextDelta { .. } => Some(RunActivity::Responding),
        RunEventKind::ToolStarted { name, .. } => {
            Some(if name.contains("search") || name.contains("fetch") {
                RunActivity::Searching
            } else {
                RunActivity::Working
            })
        }
        RunEventKind::ContextCompacted { .. } => Some(RunActivity::Compacting),
        _ => None,
    }
}

/// Live activity snapshot of one session, pushed on the profile-wide SSE
/// channel (`GET /api/v1/events`) for UI indicators without polling.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SessionActivity {
    pub session_id: String,
    pub is_running: bool,
    pub activity: Option<RunActivity>,
}

#[derive(Clone)]
struct LiveActivityDeps {
    config: Arc<RwLock<GlobalConfig>>,
}

#[derive(Clone)]
struct LiveActivityRunState {
    run_id: String,
    profile_slug: String,
    session_id: String,
    token: String,
    environment: ApnsEnvironment,
    attributes: RunActivityAttributes,
    content: RunActivityContentState,
}

impl LiveActivityRunState {
    fn terminal(&mut self, phase: LiveActivityPhase, final_state: &str, now: f64) {
        self.content.phase = phase;
        self.content.active_tool = None;
        self.content.completed_at = Some(now);
        self.content.final_state = Some(final_state.to_string());
    }
}

enum LiveActivityDispatch {
    Update(LiveActivityRunState),
    End {
        state: LiveActivityRunState,
        alert: Option<LiveActivityAlert>,
    },
}

#[derive(Clone, Default)]
pub struct RunManager {
    channels: Arc<RwLock<HashMap<SessionKey, broadcast::Sender<SessionEvent>>>>,
    active_runs: Arc<RwLock<HashMap<String, CancellationToken>>>,
    active_sessions: Arc<RwLock<HashMap<SessionKey, String>>>,
    activities: Arc<RwLock<HashMap<SessionKey, RunActivity>>>,
    // Profile-wide fan-out of SessionActivity snapshots, keyed by profile slug.
    activity_events: Arc<RwLock<HashMap<String, broadcast::Sender<SessionActivity>>>>,
    // std RwLock: touched from sync contexts where the receiver local must not
    // be held across an await.
    steer_channels:
        Arc<std::sync::RwLock<HashMap<SessionKey, mpsc::UnboundedSender<SteerRequest>>>>,
    // Serializes persist+broadcast per session so subscribers never see a
    // higher seq before a lower one (which the SSE cursor would drop).
    emit_locks: Arc<std::sync::Mutex<HashMap<SessionKey, Arc<tokio::sync::Mutex<()>>>>>,
    // Run-scoped secret brokers keyed by run_id -> (profile_slug, broker).
    // Wiped immediately when a run finishes, fails, or is cancelled.
    secret_brokers: Arc<RwLock<SecretBrokerMap>>,
    live_activity_deps: Option<LiveActivityDeps>,
    // Live Activity push tokens registered for active runs, keyed by run_id.
    live_activities: Arc<RwLock<HashMap<String, LiveActivityRunState>>>,
}

impl RunManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_live_activity_config(mut self, config: Arc<RwLock<GlobalConfig>>) -> Self {
        self.live_activity_deps = Some(LiveActivityDeps { config });
        self
    }

    pub async fn active_run_session(&self, profile_slug: &str, run_id: &str) -> Option<String> {
        self.active_sessions
            .read()
            .await
            .iter()
            .find(|((profile, _), id)| profile == profile_slug && id.as_str() == run_id)
            .map(|((_, session_id), _)| session_id.clone())
    }

    /// Associates an ActivityKit push token with an active run of `profile_slug`.
    #[allow(clippy::too_many_arguments)]
    pub async fn register_live_activity(
        &self,
        profile_slug: &str,
        session_id: &str,
        run_id: &str,
        session_title: &str,
        avatar: Option<ProfileAvatar>,
        started_at: f64,
        token: String,
        environment: ApnsEnvironment,
    ) -> bool {
        let key = (profile_slug.to_string(), session_id.to_string());
        if self
            .active_sessions
            .read()
            .await
            .get(&key)
            .map(String::as_str)
            != Some(run_id)
        {
            return false;
        }
        let initial_phase = match self.activities.read().await.get(&key) {
            Some(RunActivity::Responding) => LiveActivityPhase::Streaming,
            Some(RunActivity::Working | RunActivity::Searching) => LiveActivityPhase::Tool,
            _ => LiveActivityPhase::Thinking,
        };
        let session_title: String = session_title
            .chars()
            .take(LIVE_ACTIVITY_MAX_TITLE_CHARS)
            .collect();
        let state = LiveActivityRunState {
            run_id: run_id.to_string(),
            profile_slug: profile_slug.to_string(),
            session_id: session_id.to_string(),
            token,
            environment,
            attributes: RunActivityAttributes {
                session_id: session_id.to_string(),
                profile_slug: profile_slug.to_string(),
                run_id: run_id.to_string(),
                avatar,
                started_at,
            },
            content: RunActivityContentState {
                phase: initial_phase,
                session_title,
                active_tool: None,
                step_count: 0,
                completed_at: None,
                final_state: None,
            },
        };
        let mut states = self.live_activities.write().await;
        // At most one Live Activity per session: a new run replaces any stale token.
        states.retain(|existing_run_id, existing| {
            existing_run_id == run_id
                || existing.profile_slug != profile_slug
                || existing.session_id != session_id
        });
        states.insert(run_id.to_string(), state);
        true
    }

    /// Sends a throttled Live Activity update on key run transitions only
    /// (thinking/tool/streaming/session title, never per text delta).
    pub async fn notify_live_activity_event(&self, run_id: &str, kind: &RunEventKind) {
        let Some(deps) = self.live_activity_deps.clone() else {
            return;
        };
        let dispatches = {
            let mut states = self.live_activities.write().await;
            match kind {
                RunEventKind::ThinkingDelta { .. } => {
                    let Some(state) = states.get_mut(run_id) else {
                        return;
                    };
                    if state.content.phase == LiveActivityPhase::Thinking {
                        Vec::new()
                    } else {
                        state.content.phase = LiveActivityPhase::Thinking;
                        state.content.active_tool = None;
                        vec![LiveActivityDispatch::Update(state.clone())]
                    }
                }
                RunEventKind::TextDelta { .. } => {
                    let Some(state) = states.get_mut(run_id) else {
                        return;
                    };
                    if state.content.phase == LiveActivityPhase::Streaming {
                        Vec::new()
                    } else {
                        state.content.phase = LiveActivityPhase::Streaming;
                        state.content.active_tool = None;
                        vec![LiveActivityDispatch::Update(state.clone())]
                    }
                }
                RunEventKind::ToolStarted { name, .. } => {
                    let Some(state) = states.get_mut(run_id) else {
                        return;
                    };
                    state.content.phase = LiveActivityPhase::Tool;
                    state.content.active_tool =
                        Some(name.chars().take(LIVE_ACTIVITY_MAX_TOOL_CHARS).collect());
                    state.content.step_count = state.content.step_count.saturating_add(1);
                    vec![LiveActivityDispatch::Update(state.clone())]
                }
                RunEventKind::SessionUpdated {
                    target_session_id,
                    title: Some(title),
                    ..
                } => {
                    let title: String = title.chars().take(LIVE_ACTIVITY_MAX_TITLE_CHARS).collect();
                    let mut updates = Vec::new();
                    for (state_run_id, state) in states.iter_mut() {
                        let matches =
                            state_run_id == run_id || state.session_id == *target_session_id;
                        if matches && state.content.session_title != title {
                            state.content.session_title = title.clone();
                            updates.push(LiveActivityDispatch::Update(state.clone()));
                        }
                    }
                    updates
                }
                RunEventKind::RunCompleted { .. } => {
                    if let Some(state) = states.get_mut(run_id) {
                        state.terminal(
                            LiveActivityPhase::Completed,
                            "Completed",
                            Utc::now().timestamp() as f64,
                        );
                    }
                    // The single alerting update + end push is emitted by
                    // `finish_live_activity` once the run outcome is known.
                    Vec::new()
                }
                RunEventKind::RunFailed { .. } => {
                    if let Some(state) = states.get_mut(run_id) {
                        state.terminal(
                            LiveActivityPhase::Failed,
                            "Failed",
                            Utc::now().timestamp() as f64,
                        );
                    }
                    Vec::new()
                }
                RunEventKind::RunCancelled => {
                    if let Some(state) = states.get_mut(run_id) {
                        state.terminal(
                            LiveActivityPhase::Cancelled,
                            "Cancelled",
                            Utc::now().timestamp() as f64,
                        );
                    }
                    Vec::new()
                }
                _ => Vec::new(),
            }
        };
        for dispatch in dispatches {
            self.dispatch_live_activity_push(deps.clone(), dispatch);
        }
    }

    /// Updates the title of any Live Activity of `session_id` (manual rename).
    pub async fn notify_session_title_changed(
        &self,
        profile_slug: &str,
        session_id: &str,
        title: &str,
    ) {
        let Some(deps) = self.live_activity_deps.clone() else {
            return;
        };
        let title: String = title.chars().take(LIVE_ACTIVITY_MAX_TITLE_CHARS).collect();
        let update = {
            let mut states = self.live_activities.write().await;
            states.iter_mut().find_map(|(_, state)| {
                if state.profile_slug == profile_slug && state.session_id == session_id {
                    if state.content.session_title == title {
                        return None;
                    }
                    state.content.session_title = title.clone();
                    Some(state.clone())
                } else {
                    None
                }
            })
        };
        if let Some(state) = update {
            self.dispatch_live_activity_push(deps, LiveActivityDispatch::Update(state));
        }
    }

    /// Sends the terminal `end` push (and the optional alerting `update`
    /// before it). Returns whether a Live Activity token was registered for
    /// this run so callers can avoid a duplicate APNs alert notification.
    pub async fn finish_live_activity(
        &self,
        run_id: &str,
        terminal_status: &str,
        alert: Option<LiveActivityAlert>,
    ) -> bool {
        let Some(mut state) = self.live_activities.write().await.remove(run_id) else {
            return false;
        };
        let Some(deps) = self.live_activity_deps.clone() else {
            return true;
        };
        let (phase, label) = match terminal_status {
            "cancelled" => (LiveActivityPhase::Cancelled, "Cancelled"),
            "failed" => (LiveActivityPhase::Failed, "Failed"),
            _ => (LiveActivityPhase::Completed, "Completed"),
        };
        state.terminal(phase, label, Utc::now().timestamp() as f64);
        self.dispatch_live_activity_push(deps, LiveActivityDispatch::End { state, alert });
        true
    }

    fn dispatch_live_activity_push(&self, deps: LiveActivityDeps, dispatch: LiveActivityDispatch) {
        let manager = self.clone();
        tokio::spawn(async move {
            let (state, event, alert) = match dispatch {
                LiveActivityDispatch::Update(state) => (state, LiveActivityPushEvent::Update, None),
                LiveActivityDispatch::End { state, alert } => {
                    (state, LiveActivityPushEvent::End, alert)
                }
            };
            let apns_cfg = {
                let cfg = deps.config.read().await;
                cfg.notifiers.values().find_map(|notifier| {
                    (notifier.kind == NotifierKind::Apns)
                        .then(|| notifier.apns.clone())
                        .flatten()
                })
            };
            let Some(apns_cfg) = apns_cfg else {
                tracing::debug!(
                    run_id = %state.run_id,
                    "live activity push skipped: no APNs notifier configured"
                );
                return;
            };
            let resolved = match ResolvedApnsConfig::resolve(&apns_cfg) {
                Ok(resolved) => resolved,
                Err(err) => {
                    tracing::warn!(
                        event = "apns.live_activity_failed",
                        run_id = %state.run_id,
                        session_id = %state.session_id,
                        profile = %state.profile_slug,
                        push_event = event.as_str(),
                        error = %err,
                        "apns.live_activity_failed"
                    );
                    return;
                }
            };
            let timestamp = Utc::now().timestamp();
            let mut pushes: Vec<(LiveActivityPushEvent, Value)> = Vec::new();
            if let Some(alert) = &alert {
                pushes.push((
                    LiveActivityPushEvent::Update,
                    build_live_activity_payload(
                        LiveActivityPushEvent::Update,
                        None,
                        &state.content,
                        timestamp,
                        None,
                        Some(alert),
                    ),
                ));
            }
            let dismissal_date = (event == LiveActivityPushEvent::End)
                .then_some(timestamp + LIVE_ACTIVITY_DISMISSAL_DELAY_SECS);
            pushes.push((
                event,
                build_live_activity_payload(
                    event,
                    Some(&state.attributes),
                    &state.content,
                    timestamp,
                    dismissal_date,
                    None,
                ),
            ));

            let base_url = resolved.base_url_for(state.environment);
            for (push_event, payload) in pushes {
                match send_live_activity_push(&resolved, base_url, &state.token, &payload).await {
                    Ok(zhermex_tools::apns::ApnsSendOutcome::Sent) => {
                        tracing::info!(
                            event = "apns.live_activity_sent",
                            run_id = %state.run_id,
                            session_id = %state.session_id,
                            profile = %state.profile_slug,
                            push_event = push_event.as_str(),
                            phase = ?state.content.phase,
                            step_count = state.content.step_count,
                            "apns.live_activity_sent"
                        );
                    }
                    Ok(zhermex_tools::apns::ApnsSendOutcome::Unregistered { status, reason }) => {
                        manager.live_activities.write().await.remove(&state.run_id);
                        tracing::warn!(
                            event = "apns.live_activity_unregistered",
                            run_id = %state.run_id,
                            session_id = %state.session_id,
                            profile = %state.profile_slug,
                            push_event = push_event.as_str(),
                            status,
                            reason = %reason,
                            "apns.live_activity_unregistered"
                        );
                        break;
                    }
                    Err(err) => {
                        tracing::warn!(
                            event = "apns.live_activity_failed",
                            run_id = %state.run_id,
                            session_id = %state.session_id,
                            profile = %state.profile_slug,
                            push_event = push_event.as_str(),
                            phase = ?state.content.phase,
                            error = %err,
                            "apns.live_activity_failed"
                        );
                    }
                }
            }
        });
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

    /// Current activity per active session of a profile, for the UI indicator.
    pub async fn active_session_activities(
        &self,
        profile_slug: &str,
    ) -> HashMap<String, RunActivity> {
        self.activities
            .read()
            .await
            .iter()
            .filter(|((p, _), _)| p == profile_slug)
            .map(|((_, sid), a)| (sid.clone(), *a))
            .collect()
    }

    /// Subscribe to live session-activity snapshots of a profile.
    pub async fn subscribe_activities(
        &self,
        profile_slug: &str,
    ) -> broadcast::Receiver<SessionActivity> {
        if let Some(tx) = self.activity_events.read().await.get(profile_slug) {
            return tx.subscribe();
        }
        let mut map = self.activity_events.write().await;
        map.entry(profile_slug.to_string())
            .or_insert_with(|| broadcast::channel(256).0)
            .subscribe()
    }

    /// Publish an activity snapshot on the profile channel (fire and forget).
    pub async fn publish_activity(
        &self,
        profile_slug: &str,
        session_id: &str,
        is_running: bool,
        activity: Option<RunActivity>,
    ) {
        let tx = if let Some(tx) = self.activity_events.read().await.get(profile_slug) {
            tx.clone()
        } else {
            let mut map = self.activity_events.write().await;
            map.entry(profile_slug.to_string())
                .or_insert_with(|| broadcast::channel(256).0)
                .clone()
        };
        let _ = tx.send(SessionActivity {
            session_id: session_id.to_string(),
            is_running,
            activity,
        });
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

    /// Cancels `run_id` only when it belongs to `profile_slug`.
    /// `None` means the run is active under another profile.
    pub async fn cancel_run_scoped(&self, profile_slug: &str, run_id: &str) -> Option<bool> {
        let owner = self
            .active_sessions
            .read()
            .await
            .iter()
            .find(|(_, id)| id.as_str() == run_id)
            .map(|((profile, _), _)| profile == profile_slug);
        match owner {
            Some(false) => None,
            _ => Some(self.cancel_run(run_id).await),
        }
    }

    pub async fn register_secret_broker(
        &self,
        profile_slug: &str,
        run_id: &str,
        broker: Arc<RunSecretBroker>,
    ) {
        self.secret_brokers
            .write()
            .await
            .insert(run_id.to_string(), (profile_slug.to_string(), broker));
    }

    pub async fn wipe_secret_broker(&self, run_id: &str) {
        if let Some((_, broker)) = self.secret_brokers.write().await.remove(run_id) {
            broker.wipe();
        }
    }

    async fn secret_broker_for(
        &self,
        profile_slug: &str,
        run_id: &str,
    ) -> Result<Arc<RunSecretBroker>> {
        let guard = self.secret_brokers.read().await;
        match guard.get(run_id) {
            Some((owner, broker)) if owner == profile_slug => Ok(broker.clone()),
            _ => Err(ZhermexError::NotFound(format!(
                "active run '{run_id}' not found"
            ))),
        }
    }

    pub async fn submit_run_secret(
        &self,
        profile_slug: &str,
        run_id: &str,
        request_id: &str,
        value: String,
    ) -> Result<PendingSecretRequest> {
        let broker = self.secret_broker_for(profile_slug, run_id).await?;
        broker.provide(request_id, value)
    }

    pub async fn cancel_run_secret(
        &self,
        profile_slug: &str,
        run_id: &str,
        request_id: &str,
    ) -> Result<PendingSecretRequest> {
        let broker = self.secret_broker_for(profile_slug, run_id).await?;
        broker.cancel_request(request_id)
    }

    pub async fn pending_secrets_for_run(
        &self,
        profile_slug: &str,
        run_id: &str,
    ) -> Vec<PendingSecretRequest> {
        match self.secret_broker_for(profile_slug, run_id).await {
            Ok(broker) => broker.list_pending(),
            Err(_) => Vec::new(),
        }
    }

    async fn emit_lock(&self, key: SessionKey) -> tokio::sync::OwnedMutexGuard<()> {
        let lock = {
            let mut locks = self.emit_locks.lock().expect("emit locks mutex poisoned");
            locks.entry(key).or_default().clone()
        };
        lock.lock_owned().await
    }

    /// Drops the per-session broadcast channel and emit lock (session deleted).
    pub async fn drop_session_channel(&self, profile_slug: &str, session_id: &str) {
        let key = (profile_slug.to_string(), session_id.to_string());
        self.channels.write().await.remove(&key);
        self.emit_locks
            .lock()
            .expect("emit locks mutex poisoned")
            .remove(&key);
    }

    /// Removes `key`'s channel only if nobody is subscribed and no run is
    /// active — called after a run settles so disconnected sessions never leak.
    async fn maybe_prune_session_channel(&self, profile_slug: &str, session_id: &str) {
        let key = (profile_slug.to_string(), session_id.to_string());
        if self.active_sessions.read().await.contains_key(&key) {
            return;
        }
        let idle = self
            .channels
            .read()
            .await
            .get(&key)
            .is_some_and(|tx| tx.receiver_count() == 0);
        if idle {
            self.drop_session_channel(profile_slug, session_id).await;
        }
    }

    /// Prunes every idle session channel (no receivers, no active run).
    /// Returns the number of channels removed.
    pub async fn prune_idle_channels(&self) -> usize {
        let active = self.active_sessions.read().await;
        let keys: Vec<SessionKey> = self.channels.read().await.keys().cloned().collect();
        let mut removed = 0usize;
        for key in keys {
            if active.contains_key(&key) {
                continue;
            }
            let idle = self
                .channels
                .read()
                .await
                .get(&key)
                .is_some_and(|tx| tx.receiver_count() == 0);
            if idle {
                self.channels.write().await.remove(&key);
                self.emit_locks
                    .lock()
                    .expect("emit locks mutex poisoned")
                    .remove(&key);
                removed += 1;
            }
        }
        removed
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

    /// Id of the active run of a session, if any (used to attach queue events).
    pub async fn active_run_id(&self, profile_slug: &str, session_id: &str) -> Option<String> {
        self.active_sessions
            .read()
            .await
            .get(&(profile_slug.to_string(), session_id.to_string()))
            .cloned()
    }

    /// Injects a user message into the active run (steering). The message is
    /// persisted by the run loop at the next boundary. If the run just ended,
    /// falls back to a normal send so the message is never lost.
    pub async fn steer_session(
        &self,
        state: AppState,
        profile_slug: &str,
        session_id: &str,
        parts: Vec<ContentPart>,
    ) -> Result<(String, String)> {
        self.steer_session_traced(
            state,
            profile_slug,
            session_id,
            parts,
            RunTraceContext::default(),
        )
        .await
    }

    pub async fn steer_session_traced(
        &self,
        state: AppState,
        profile_slug: &str,
        session_id: &str,
        parts: Vec<ContentPart>,
        trace: RunTraceContext,
    ) -> Result<(String, String)> {
        self.steer_session_traced_with_skills(
            state,
            profile_slug,
            session_id,
            parts,
            Vec::new(),
            trace,
        )
        .await
    }

    pub async fn steer_session_traced_with_skills(
        &self,
        state: AppState,
        profile_slug: &str,
        session_id: &str,
        parts: Vec<ContentPart>,
        explicit_skills: Vec<String>,
        trace: RunTraceContext,
    ) -> Result<(String, String)> {
        let layout = state.home.profile(profile_slug)?;
        let preloaded_skills = resolve_preloaded_skills(&layout, &parts, &explicit_skills)?;

        let key = (profile_slug.to_string(), session_id.to_string());
        let run_id = self
            .active_sessions
            .read()
            .await
            .get(&key)
            .cloned()
            .ok_or_else(|| ZhermexError::Conflict("no active run for this session".to_string()))?;

        let message_id = Uuid::now_v7().to_string();
        let sender = self
            .steer_channels
            .read()
            .expect("steer channels mutex poisoned")
            .get(&key)
            .cloned();
        if let Some(tx) = sender {
            let (parts_count, chars) = parts_stats(&parts);
            let req = SteerRequest {
                message_id: message_id.clone(),
                parts,
                preloaded_skills,
            };
            match tx.send(req) {
                Ok(()) => {
                    let req_id = trace.request_id.as_deref().unwrap_or("");
                    let user_id = trace.user_id.as_deref().unwrap_or("");
                    tracing::info!(
                        event = "run.steered",
                        phase = "requested",
                        request_id = %req_id,
                        run_id = %run_id,
                        session_id = %session_id,
                        profile = %profile_slug,
                        user_id = %user_id,
                        source = "chat",
                        parts_count,
                        chars,
                        "run.steered"
                    );
                    return Ok((run_id, message_id));
                }
                // Channel closed: the run just ended, recover the message and
                // fall through to a fresh run so it is never lost.
                Err(back) => {
                    return self
                        .start_user_message_run_inner(
                            state,
                            profile_slug.to_string(),
                            session_id.to_string(),
                            back.0.parts,
                            explicit_skills,
                            trace,
                            "steer",
                        )
                        .await
                        .map(|(run, msg)| (run.id, msg.id));
                }
            }
        }

        Err(ZhermexError::Conflict(
            "no active run for this session".to_string(),
        ))
    }

    /// Restarts a run on the session's existing last user message without
    /// inserting a new one (retry after a failed run): the run loop rebuilds
    /// history from SQLite, so the failed prompt is re-sent as-is.
    pub async fn retry_session(
        &self,
        state: AppState,
        profile_slug: String,
        session_id: String,
        trace_ctx: RunTraceContext,
    ) -> Result<(RunRecord, MessageRecord)> {
        let key = (profile_slug.clone(), session_id.clone());
        // Same reservation pattern as `start_user_message_run_traced`.
        {
            let mut active_sessions = self.active_sessions.write().await;
            if active_sessions.contains_key(&key) {
                return Err(ZhermexError::Conflict(
                    "a run is already in progress for this session".to_string(),
                ));
            }
            active_sessions.insert(key.clone(), String::new());
            self.activities
                .write()
                .await
                .insert(key.clone(), RunActivity::Thinking);
            drop(active_sessions);
            self.publish_activity(
                &profile_slug,
                &session_id,
                true,
                Some(RunActivity::Thinking),
            )
            .await;
        }

        let result = self
            .prepare_and_spawn_run(
                state,
                profile_slug,
                session_id,
                None,
                Vec::new(),
                trace_ctx,
                key.clone(),
                "retry",
            )
            .await;
        if result.is_err() {
            let mut active_sessions = self.active_sessions.write().await;
            if active_sessions.get(&key).is_some_and(String::is_empty) {
                active_sessions.remove(&key);
                self.activities.write().await.remove(&key);
                drop(active_sessions);
                self.publish_activity(&key.0, &key.1, false, None).await;
            }
        }
        result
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
        self.start_user_message_run_traced_with_skills(
            state,
            profile_slug,
            session_id,
            parts,
            Vec::new(),
            trace_ctx,
        )
        .await
    }

    pub async fn start_user_message_run_traced_with_skills(
        &self,
        state: AppState,
        profile_slug: String,
        session_id: String,
        parts: Vec<ContentPart>,
        explicit_skills: Vec<String>,
        trace_ctx: RunTraceContext,
    ) -> Result<(RunRecord, MessageRecord)> {
        self.start_user_message_run_inner(
            state,
            profile_slug,
            session_id,
            parts,
            explicit_skills,
            trace_ctx,
            "message",
        )
        .await
    }

    /// Cron-triggered run: same mechanics as a user message run, but the
    /// queued/started log records `trigger = "cron"`.
    pub async fn start_cron_run_traced(
        &self,
        state: AppState,
        profile_slug: String,
        session_id: String,
        parts: Vec<ContentPart>,
        trace_ctx: RunTraceContext,
    ) -> Result<(RunRecord, MessageRecord)> {
        self.start_user_message_run_inner(
            state,
            profile_slug,
            session_id,
            parts,
            Vec::new(),
            trace_ctx,
            "cron",
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn start_user_message_run_inner(
        &self,
        state: AppState,
        profile_slug: String,
        session_id: String,
        parts: Vec<ContentPart>,
        explicit_skills: Vec<String>,
        trace_ctx: RunTraceContext,
        trigger: &'static str,
    ) -> Result<(RunRecord, MessageRecord)> {
        if parts.is_empty() {
            return Err(ZhermexError::Validation(
                "message content must not be empty".to_string(),
            ));
        }
        let key = (profile_slug.clone(), session_id.clone());
        // Reserve the session before any write so two concurrent submissions
        // cannot both persist a message (the loser would leave an orphan).
        {
            let mut active_sessions = self.active_sessions.write().await;
            if active_sessions.contains_key(&key) {
                return Err(ZhermexError::Conflict(
                    "a run is already in progress for this session".to_string(),
                ));
            }
            active_sessions.insert(key.clone(), String::new());
            self.activities
                .write()
                .await
                .insert(key.clone(), RunActivity::Thinking);
            drop(active_sessions);
            self.publish_activity(
                &profile_slug,
                &session_id,
                true,
                Some(RunActivity::Thinking),
            )
            .await;
        }

        let result = self
            .prepare_and_spawn_run(
                state,
                profile_slug,
                session_id,
                Some(parts),
                explicit_skills,
                trace_ctx,
                key.clone(),
                trigger,
            )
            .await;
        if result.is_err() {
            let mut active_sessions = self.active_sessions.write().await;
            if active_sessions.get(&key).is_some_and(String::is_empty) {
                active_sessions.remove(&key);
                self.activities.write().await.remove(&key);
                drop(active_sessions);
                self.publish_activity(&key.0, &key.1, false, None).await;
            }
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    async fn prepare_and_spawn_run(
        &self,
        state: AppState,
        profile_slug: String,
        session_id: String,
        // `None` = retry: no new user message, the run re-sends the last
        // persisted user prompt as-is.
        parts: Option<Vec<ContentPart>>,
        explicit_skills: Vec<String>,
        trace_ctx: RunTraceContext,
        key: SessionKey,
        trigger: &'static str,
    ) -> Result<(RunRecord, MessageRecord)> {
        let store = state.profile_store(&profile_slug).await?;
        let session = store
            .get_session(&session_id)?
            .ok_or_else(|| ZhermexError::NotFound(format!("session '{session_id}' not found")))?;

        let profile_layout = state.home.profile(&profile_slug)?;
        // Validate & load preloaded skills before inserting any user message so
        // ambiguous/missing/oversized skills fail cleanly without leaving orphans.
        let preloaded_skills = match &parts {
            Some(parts) => resolve_preloaded_skills(&profile_layout, parts, &explicit_skills)?,
            None => Vec::new(),
        };

        let run_source: &'static str = if is_cron_session(Some(&session)) {
            "cron"
        } else {
            "chat"
        };
        let req_id_str = trace_ctx.request_id.as_deref().unwrap_or("");
        let user_id_str = trace_ctx.user_id.as_deref().unwrap_or("");

        let is_first_message = store.count_messages(&session_id)? == 0;
        let user_msg = match &parts {
            Some(parts) => {
                let attachment_ids = extract_attachment_ids(parts);
                let msg =
                    store.insert_message(&session_id, None, MessageRole::User, parts, None)?;
                let (parts_count, chars) = parts_stats(parts);
                tracing::info!(
                    event = "message.committed",
                    request_id = %req_id_str,
                    run_id = "",
                    session_id = %session_id,
                    profile = %profile_slug,
                    user_id = %user_id_str,
                    source = %run_source,
                    message_id = %msg.id,
                    role = "user",
                    parts_count,
                    chars,
                    "message.committed"
                );
                if !attachment_ids.is_empty() {
                    store.link_attachments_to_message(&attachment_ids, &session_id, &msg.id)?;
                }
                msg
            }
            None => store
                .list_messages(&session_id)?
                .into_iter()
                .rev()
                .find(|m| m.role == MessageRole::User)
                .ok_or_else(|| ZhermexError::Validation("no user message to retry".to_string()))?,
        };
        // Retry path: re-extract any inline `/slug` tokens from the retried message.
        let preloaded_skills = if parts.is_none() {
            resolve_preloaded_skills(&profile_layout, &user_msg.parts, &[])?
        } else {
            preloaded_skills
        };

        // Attachment-only first message: fall back to the first filename so the
        // thread still gets a usable placeholder title and auto-rename seed.
        let first_text = parts.as_ref().and_then(|parts| {
            let text = parts.iter().find_map(|p| match p {
                ContentPart::Text { text } => {
                    let t = text.trim();
                    (!t.is_empty()).then(|| t.to_string())
                }
                _ => None,
            });
            text.or_else(|| {
                parts.iter().find_map(|p| match p {
                    ContentPart::Attachment { filename, .. } => Some(filename.clone()),
                    _ => None,
                })
            })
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

        let profile_cfg = ProfileConfig::load_or_create(&profile_layout.config_path())?;
        let model_name = session
            .model_override
            .clone()
            .unwrap_or_else(|| profile_cfg.model.name.clone());

        let run = store.create_run(&session_id, &model_name)?;
        let cancel = CancellationToken::new();

        self.active_sessions
            .write()
            .await
            .insert(key.clone(), run.id.clone());
        self.active_runs
            .write()
            .await
            .insert(run.id.clone(), cancel.clone());

        tracing::info!(
            event = "run.queued",
            request_id = %req_id_str,
            run_id = %run.id,
            session_id = %session_id,
            profile = %profile_slug,
            user_id = %user_id_str,
            source = %run_source,
            model = %model_name,
            trigger,
            "run.queued"
        );

        if let Some((prompt_text, placeholder_title)) = auto_rename_seed {
            let title_manager = self.clone();
            let title_state = state.clone();
            let title_store = store.clone();
            let title_slug = profile_slug.clone();
            let title_sid = session_id.clone();
            let title_run_id = run.id.clone();
            let title_model = model_name.clone();
            let title_cfg = profile_cfg.clone();
            let title_source = run_source;
            let title_req = req_id_str.to_string();
            let title_user = user_id_str.to_string();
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
                        title_source,
                        title_req,
                        title_user,
                        prompt_text,
                        placeholder_title,
                    )
                    .await;
                }
                .instrument(title_span),
            );
        }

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
            "gen_ai.usage.cache_read.input_tokens" = tracing::field::Empty,
            "gen_ai.usage.cache_creation.input_tokens" = tracing::field::Empty,
            total_tokens = tracing::field::Empty,
            ttft_ms = tracing::field::Empty,
            duration_ms = tracing::field::Empty,
            error = tracing::field::Empty,
        );

        // Per-run steering channel; consumed by the run loop at turn boundaries.
        let (steer_tx, steer_rx) = mpsc::unbounded_channel::<SteerRequest>();
        self.steer_channels
            .write()
            .expect("steer channels mutex poisoned")
            .insert(key.clone(), steer_tx);

        spawn_run_task(SpawnRunTaskArgs {
            manager: self.clone(),
            state,
            store,
            profile_slug,
            session_id,
            session_title,
            run_id: run.id.clone(),
            run_model: model_name,
            run_source,
            profile_cfg,
            preloaded_skills,
            cancel,
            steer_rx,
            key,
            trace: trace_ctx,
            run_span,
        });

        Ok((run, user_msg))
    }
}

/// Arguments for [`spawn_run_task`]; grouped so the call site stays readable.
#[allow(clippy::type_complexity)]
struct SpawnRunTaskArgs {
    manager: RunManager,
    state: AppState,
    store: ProfileStore,
    profile_slug: String,
    session_id: String,
    session_title: String,
    run_id: String,
    run_model: String,
    run_source: &'static str,
    profile_cfg: ProfileConfig,
    preloaded_skills: Vec<PreloadedSkill>,
    cancel: CancellationToken,
    steer_rx: mpsc::UnboundedReceiver<SteerRequest>,
    key: SessionKey,
    trace: RunTraceContext,
    run_span: tracing::Span,
}

/// Spawns the detached run task. Kept out of `start_user_message_run_traced`'s
/// async body so the spawned block (which drains the queue and may start the
/// next run) does not become part of that function's future type — the
/// recursion makes the future impossible to prove `Send`.
fn spawn_run_task(args: SpawnRunTaskArgs) {
    let SpawnRunTaskArgs {
        manager,
        state,
        store,
        profile_slug,
        session_id,
        session_title,
        run_id,
        run_model,
        run_source,
        profile_cfg,
        preloaded_skills,
        cancel,
        steer_rx,
        key,
        trace,
        run_span,
    } = args;
    let run_span_for_task = run_span.clone();
    tokio::spawn(
        async move {
                let started_at = Instant::now();
                let secret_broker = Arc::new(RunSecretBroker::new());
                manager
                    .register_secret_broker(&profile_slug, &run_id, secret_broker.clone())
                    .await;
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
                    preloaded_skills,
                    &trace,
                    cancel,
                    steer_rx,
                    secret_broker.clone(),
                )
                .await;
                // Always wipe the run-scoped secret broker as soon as execution settles.
                manager.wipe_secret_broker(&run_id).await;
                let duration_ms = started_at.elapsed().as_millis() as u64;
                let failed_err = outcome.as_ref().err().map(ToString::to_string);
                let session_record = store.get_session(&session_id).ok().flatten();
                let latest_title = session_record
                    .as_ref()
                    .map(|s| s.title.clone())
                    .unwrap_or_else(|| session_title.clone());
                let elapsed = started_at.elapsed();
                let (alert_title, alert_body) = long_run_notification_content(
                    &latest_title,
                    elapsed,
                    failed_err.as_deref(),
                );
                let had_live_activity = manager
                    .finish_live_activity(
                        &run_id,
                        outcome.as_ref().ok().map(|s| s.status).unwrap_or("failed"),
                        Some(LiveActivityAlert {
                            title: alert_title,
                            body: alert_body,
                        }),
                    )
                    .await;
                secret_broker.wipe();

                match outcome {
                    Ok(ref summary) => {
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
                            run_span_for_task.record(
                                "gen_ai.usage.cache_read.input_tokens",
                                u.cache_read_tokens(),
                            );
                            run_span_for_task.record(
                                "gen_ai.usage.cache_creation.input_tokens",
                                u.cache_creation_input_tokens,
                            );
                            run_span_for_task.record("total_tokens", u.total_tokens);
                        }
                        let req_id = trace.request_id.as_deref().unwrap_or("");
                        let user_id = trace.user_id.as_deref().unwrap_or("");
                        let error_class = if summary.status == "failed" {
                            "tool_iteration_limit"
                        } else {
                            ""
                        };
                        tracing::info!(
                            event = "run.finished",
                            request_id = %req_id,
                            run_id = %run_id,
                            session_id = %session_id,
                            profile = %profile_slug,
                            user_id = %user_id,
                            source = %run_source,
                            model = %run_model,
                            status = %summary.status,
                            error_class,
                            turns = summary.turns_count,
                            duration_ms,
                            ttft_ms = ?summary.ttft_ms,
                            prompt_tokens = summary.usage.as_ref().map(|u| u.prompt_tokens).unwrap_or(0),
                            completion_tokens = summary.usage.as_ref().map(|u| u.completion_tokens).unwrap_or(0),
                            total_tokens = summary.usage.as_ref().map(|u| u.total_tokens).unwrap_or(0),
                            cached_tokens = summary.usage.as_ref().map(|u| u.cached_tokens).unwrap_or(0),
                            cache_read_input_tokens = summary.usage.as_ref().map(|u| u.cache_read_input_tokens).unwrap_or(0),
                            cache_creation_input_tokens = summary.usage.as_ref().map(|u| u.cache_creation_input_tokens).unwrap_or(0),
                            "run.finished"
                        );
                    }
                    Err(ref err) => {
                        run_span_for_task.record("status", "failed");
                        run_span_for_task.record("duration_ms", duration_ms);
                        run_span_for_task.record("error", tracing::field::display(&err));
                        let session_still_exists =
                            store.get_session(&session_id).ok().flatten().is_some();
                        let req_id = trace.request_id.as_deref().unwrap_or("");
                        let user_id = trace.user_id.as_deref().unwrap_or("");
                        if session_still_exists {
                            tracing::error!(
                                event = "run.failed",
                                request_id = %req_id,
                                run_id = %run_id,
                                session_id = %session_id,
                                profile = %profile_slug,
                                user_id = %user_id,
                                source = %run_source,
                                model = %run_model,
                                error_class = err.error_class(),
                                turns = 0,
                                duration_ms,
                                error = %err,
                                "run.failed"
                            );
                            tracing::error!(
                                event = "run.finished",
                                request_id = %req_id,
                                run_id = %run_id,
                                session_id = %session_id,
                                profile = %profile_slug,
                                user_id = %user_id,
                                source = %run_source,
                                model = %run_model,
                                status = "failed",
                                error_class = err.error_class(),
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
                            let _ = store.prune_run_deltas(&session_id, &run_id);
                        } else {
                            tracing::debug!(
                                run_id = %run_id,
                                session_id = %session_id,
                                "run stopped after session was deleted"
                            );
                        }
                    }
                }

                if let Ok(ref summary) = outcome
                    && summary.status == "completed"
                    && run_source == "chat"
                    && session_record.is_some()
                {
                    crate::skill_reflection::maybe_spawn_skill_reflection(
                        state.clone(),
                        store.clone(),
                        profile_slug.clone(),
                        session_id.clone(),
                        run_id.clone(),
                        run_model.clone(),
                        trace.clone(),
                    );
                }

                // Cron runs already notify through their own `notify_policy`; the generic
                // long-run notification would only duplicate it.
                if !is_cron_session(session_record.as_ref()) {
                    maybe_notify_long_run(
                        &state,
                        &profile_cfg,
                        &latest_title,
                        started_at.elapsed(),
                        failed_err.as_deref(),
                        &trace,
                        &profile_slug,
                        &session_id,
                        &run_id,
                        run_source,
                        had_live_activity,
                    )
                    .await;
                }

                manager.active_runs.write().await.remove(&run_id);
                {
                    let mut sessions_map = manager.active_sessions.write().await;
                    if sessions_map.get(&key).map(String::as_str) == Some(run_id.as_str()) {
                        sessions_map.remove(&key);
                        manager.activities.write().await.remove(&key);
                        drop(sessions_map);
                        manager
                            .publish_activity(&profile_slug, &session_id, false, None)
                            .await;
                    }
                }
                manager
                    .steer_channels
                    .write()
                    .expect("steer channels mutex poisoned")
                    .remove(&key);

                // Free the per-session broadcast channel when nobody is
                // subscribed and no follow-up run is active (queue drain).
                manager
                    .maybe_prune_session_channel(&profile_slug, &session_id)
                    .await;

                // Drain the durable queue after a clean terminal state. Failed
                // runs keep the queue paused for the user to retry (issue #17);
                // after an unclean shutdown no run task exists, so nothing
                // starts silently either.
                let terminal_status = outcome.as_ref().ok().map(|s| s.status);
                if matches!(terminal_status, Some("completed") | Some("cancelled"))
                    && !is_cron_session(session_record.as_ref())
                    && store.get_session(&session_id).ok().flatten().is_some()
                    && let Err(err) = drain_session_queue(
                        &manager,
                        &state,
                        &store,
                        &profile_slug,
                        &session_id,
                        &trace,
                    )
                    .await
                {
                    tracing::warn!(
                        error = %err,
                        session_id = %session_id,
                        "queue drain failed; message re-queued"
                    );
                }
            }
            .instrument(run_span),
        );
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
    mut preloaded_skills: Vec<PreloadedSkill>,
    trace: &RunTraceContext,
    cancel: CancellationToken,
    mut steer_rx: mpsc::UnboundedReceiver<SteerRequest>,
    secret_broker: Arc<RunSecretBroker>,
) -> Result<RunExecutionSummary> {
    let req_id_str = trace.request_id.as_deref().unwrap_or("");
    let user_id_str = trace.user_id.as_deref().unwrap_or("");
    // Turn = one user message through the final assistant response, so the
    // clock covers every LLM call and tool iteration of this run.
    let run_clock = Instant::now();
    tracing::info!(
        event = "run.started",
        request_id = %req_id_str,
        run_id = %run_id,
        session_id = %session_id,
        profile = %profile_slug,
        user_id = %user_id_str,
        source = %run_source,
        model = %model_name,
        "run.started"
    );

    for skill in &preloaded_skills {
        tracing::info!(
            event = "skill.preloaded",
            request_id = %req_id_str,
            run_id = %run_id,
            session_id = %session_id,
            profile = %profile_slug,
            user_id = %user_id_str,
            source = %run_source,
            skill_slug = %skill.slug,
            size_bytes = skill.content.len(),
            "skill.preloaded"
        );
    }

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
    // Set when the assistant still requests tool calls on the last allowed
    // iteration: the run ends before the model's intent is satisfied.
    let mut tool_cap_hit = false;
    // True once the assistant produced visible output (text/thinking/tool
    // calls) or completed a full turn — used by the `run.cancelled` log.
    let mut had_output = false;

    // Current tool-iteration limit (reloaded each turn from the profile config).
    let mut tool_iteration_limit = MAX_TOOL_ITERATIONS;
    for iteration in 0.. {
        if cancel.is_cancelled() {
            cancelled = true;
            break;
        }

        // Steers that arrived while a tool was executing are injected here: the
        // tool (v1) is allowed to finish, then the messages join the history
        // before the next LLM call. Pending steers are dropped if the run is
        // cancelled at the same moment.
        let mut steered = false;
        while let Ok(req) = steer_rx.try_recv() {
            persist_steer(
                manager,
                store,
                profile_slug,
                session_id,
                run_id,
                &req,
                trace,
                run_source,
            )
            .await?;
            merge_preloaded_skills(
                &mut preloaded_skills,
                req.preloaded_skills,
                trace,
                run_id,
                session_id,
                profile_slug,
                run_source,
            );
            steered = true;
        }

        // Reload profile config each turn so agent config_patch / memory / skill changes take effect immediately
        let profile_cfg = ProfileConfig::load_or_create(&layout.config_path())
            .unwrap_or_else(|_| initial_profile_cfg.clone());
        tool_iteration_limit = profile_cfg
            .tools
            .max_tool_iterations
            .unwrap_or(MAX_TOOL_ITERATIONS)
            .max(1);
        if iteration >= tool_iteration_limit {
            break;
        }
        let capture_content = state.config.read().await.observability.otlp.capture_content;
        let secret_provider_res: Option<std::result::Result<Arc<dyn SecretProvider>, String>> =
            if profile_cfg.tools.secrets.provider == SecretsProviderKind::None {
                None
            } else {
                Some(
                    build_secret_provider(&profile_cfg.tools.secrets, store)
                        .and_then(|opt| {
                            opt.ok_or_else(|| {
                                ZhermexError::Config("secret provider disabled".to_string())
                            })
                        })
                        .map_err(|e| e.to_string()),
                )
            };
        let active_secret_provider: Option<Arc<dyn SecretProvider>> = secret_provider_res
            .as_ref()
            .and_then(|res| res.as_ref().ok().cloned());
        if let Some(Err(ref err_msg)) = secret_provider_res {
            tracing::warn!(
                profile = %profile_slug,
                error = %err_msg,
                "failed to initialize profile secret provider"
            );
        }
        let resolved_profile_cfg =
            resolve_profile_config_secrets(active_secret_provider.as_deref(), &profile_cfg).await;
        let provider =
            resolve_provider(state, &profile_cfg, active_secret_provider.as_deref()).await?;
        let cron_state = state.clone();
        let cron_trace = trace.clone();
        let cron_trigger = Arc::new(move |slug: String, cron_id: String| {
            let st = cron_state.clone();
            let tr = cron_trace.clone();
            tokio::spawn(async move {
                let _ = st
                    .cron_engine
                    .trigger_now_traced(st.clone(), slug, cron_id, tr)
                    .await;
            });
        });

        let session_hook = Arc::new(ServerSessionHook {
            manager: manager.clone(),
            store: store.clone(),
        });

        let hook_mgr = manager.clone();
        let hook_store = store.clone();
        let hook_slug = profile_slug.to_string();
        let hook_sid = session_id.to_string();
        let hook_rid = run_id.to_string();
        let secret_event_hook: SecretEventHook = Arc::new(move |ev: RunEventKind| {
            let mgr = hook_mgr.clone();
            let st = hook_store.clone();
            let slug = hook_slug.clone();
            let sid = hook_sid.clone();
            let rid = hook_rid.clone();
            Box::pin(async move {
                let _ = emit_event(&mgr, &st, &slug, &sid, &rid, ev).await;
            })
        });

        let mut registry = build_builtin_registry(
            state.home.clone(),
            layout.clone(),
            state.config.clone(),
            resolved_profile_cfg.clone(),
            store.clone(),
            Some(state.global_store.clone()),
            Some(state.mcp_manager.clone()),
            Some(cron_trigger),
            Some(session_hook),
            SecretRuntime {
                broker: Some(secret_broker.clone()),
                event_hook: Some(secret_event_hook),
                provider: secret_provider_res,
            },
        );

        // Attach live MCP server tools (`mcp__<server>__*`)
        if !resolved_profile_cfg.mcp_servers.is_empty() {
            let mcp_tools = state
                .mcp_manager
                .tools_for_profile(
                    profile_slug,
                    &resolved_profile_cfg.mcp_servers,
                    &resolved_profile_cfg.env,
                )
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

        // Only load the active window (post-compaction) of history: the
        // pre-compaction messages are folded into the persisted summary.
        let active_records =
            store.list_messages_after_id(session_id, current_through_id.as_deref())?;
        let active_history: Vec<ChatMessage> = active_records
            .iter()
            .map(MessageRecord::to_chat_message)
            .collect();
        let mut messages = ContextBuilder::new(&layout, &profile_cfg).build_messages_with_context(
            current_summary.as_deref(),
            &preloaded_skills,
            active_history,
        )?;

        let uploads_limits = state.config.read().await.uploads;
        let tool_defs = registry.definitions();
        let compactions = store.list_session_compactions(session_id)?;
        let latest_compaction_after_id = compactions.last().map(|c| c.after_message_id.as_str());

        let threshold =
            resolve_compaction_threshold(&profile_cfg, provider.as_ref(), model_name).await;
        let estimated_tokens = estimate_active_context_tokens(
            &messages,
            &active_records,
            &tool_defs,
            &uploads_limits,
            current_summary.is_some(),
            latest_compaction_after_id,
        );
        if threshold > 0 && estimated_tokens >= threshold {
            match find_auto_compaction_split(&active_records) {
                Some(split) => {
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
                    tracing::info!(
                        event = "context.compaction.started",
                        request_id = %req_id_str,
                        run_id = %run_id,
                        session_id = %session_id,
                        profile = %profile_slug,
                        user_id = %user_id_str,
                        source = %run_source,
                        mode = "auto",
                        model = %model_name,
                        messages_to_compact = split,
                        estimated_tokens,
                        threshold_tokens = threshold,
                        "context.compaction.started"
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
                    let compact_duration_ms = compact_started.elapsed().as_millis() as u64;
                    compact_span.record("duration_ms", compact_duration_ms);

                    match compact_result {
                        Ok(new_summary) if !new_summary.trim().is_empty() => {
                            let summary_chars = new_summary.chars().count();
                            compact_span.record("summary_chars", summary_chars);
                            let through_id = active_records[split - 1].id.clone();
                            let after_id = active_records
                                .last()
                                .map(|m| m.id.clone())
                                .unwrap_or_else(|| through_id.clone());
                            let _ =
                                store.update_session_summary(session_id, &new_summary, &through_id);
                            let _ = store.record_session_compaction(
                                session_id,
                                &after_id,
                                &through_id,
                                split,
                                summary_chars,
                                "auto",
                            );
                            let _ = emit_event(
                                manager,
                                store,
                                profile_slug,
                                session_id,
                                run_id,
                                RunEventKind::ContextCompacted {
                                    compacted_messages: split,
                                    summary_chars,
                                    after_message_id: Some(after_id),
                                    through_message_id: Some(through_id.clone()),
                                },
                            )
                            .await;
                            tracing::info!(
                                event = "context.compaction.completed",
                                request_id = %req_id_str,
                                run_id = %run_id,
                                session_id = %session_id,
                                profile = %profile_slug,
                                user_id = %user_id_str,
                                source = %run_source,
                                mode = "auto",
                                model = %model_name,
                                compacted_messages = split,
                                summary_chars,
                                duration_ms = compact_duration_ms,
                                "context.compaction.completed"
                            );
                            current_summary = Some(new_summary);
                            current_through_id = Some(through_id);
                            let remaining_records = store.list_messages_after_id(
                                session_id,
                                current_through_id.as_deref(),
                            )?;
                            let remaining_history: Vec<ChatMessage> = remaining_records
                                .iter()
                                .map(MessageRecord::to_chat_message)
                                .collect();
                            messages = ContextBuilder::new(&layout, &profile_cfg)
                                .build_messages_with_context(
                                    current_summary.as_deref(),
                                    &preloaded_skills,
                                    remaining_history,
                                )?;
                        }
                        Ok(_) => {
                            tracing::info!(
                                event = "context.compaction.skipped",
                                request_id = %req_id_str,
                                run_id = %run_id,
                                session_id = %session_id,
                                profile = %profile_slug,
                                user_id = %user_id_str,
                                source = %run_source,
                                mode = "auto",
                                reason = "empty_summary",
                                model = %model_name,
                                estimated_tokens,
                                threshold_tokens = threshold,
                                "context.compaction.skipped"
                            );
                        }
                        Err(err) => {
                            tracing::warn!(
                                event = "context.compaction.failed",
                                request_id = %req_id_str,
                                run_id = %run_id,
                                session_id = %session_id,
                                profile = %profile_slug,
                                user_id = %user_id_str,
                                source = %run_source,
                                mode = "auto",
                                error_class = err.error_class(),
                                duration_ms = compact_duration_ms,
                                error = %err,
                                "context.compaction.failed"
                            );
                        }
                    }
                }
                None => {
                    tracing::info!(
                        event = "context.compaction.skipped",
                        request_id = %req_id_str,
                        run_id = %run_id,
                        session_id = %session_id,
                        profile = %profile_slug,
                        user_id = %user_id_str,
                        source = %run_source,
                        mode = "auto",
                        reason = "no_safe_split",
                        model = %model_name,
                        estimated_tokens,
                        threshold_tokens = threshold,
                        "context.compaction.skipped"
                    );
                }
            }
        } else if threshold > 0 {
            tracing::debug!(
                event = "context.compaction.skipped",
                request_id = %req_id_str,
                run_id = %run_id,
                session_id = %session_id,
                profile = %profile_slug,
                user_id = %user_id_str,
                source = %run_source,
                mode = "auto",
                reason = "below_threshold",
                model = %model_name,
                estimated_tokens,
                threshold_tokens = threshold,
                "context.compaction.skipped"
            );
        }

        let turn_num = (iteration + 1) as u64;
        let provider_name = profile_cfg.model.provider.clone();
        let prompt_preview = capture_content.then(|| format_last_prompt_preview(&messages));

        // Hydrate attachment parts (transient, DB rows untouched). Vision
        // probing only runs when an image attachment is actually present, so
        // normal text turns pay zero extra latency.
        let has_image_attachment = messages.iter().any(|m| {
            m.role == MessageRole::User
                && m.parts.iter().any(|p| {
                    matches!(p, ContentPart::Attachment { mime_type, .. }
                        if crate::attachments::is_safe_inline_image(mime_type))
                })
        });
        let model_supports_vision = if has_image_attachment {
            crate::attachments::probe_model_vision(provider.as_ref(), model_name).await
        } else {
            None
        };
        let has_vision_tool = tool_defs.iter().any(|t| t.name == "vision_analyze");
        let messages = crate::attachments::hydrate_messages_for_llm(
            store,
            &layout,
            messages,
            &uploads_limits,
            model_supports_vision,
            has_vision_tool,
        )
        .await;

        tracing::info!(
            event = "run.iteration",
            request_id = %req_id_str,
            run_id = %run_id,
            session_id = %session_id,
            profile = %profile_slug,
            user_id = %user_id_str,
            source = %run_source,
            model = %model_name,
            iteration = turn_num,
            message_count = messages.len(),
            tool_count = tool_defs.len(),
            "run.iteration"
        );

        let request = ChatRequest {
            model: model_name.to_string(),
            messages,
            tools: tool_defs,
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
            "gen_ai.usage.cache_read.input_tokens" = tracing::field::Empty,
            "gen_ai.usage.cache_creation.input_tokens" = tracing::field::Empty,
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
                maybe_steer = steer_rx.recv() => {
                    if let Some(req) = maybe_steer {
                        persist_steer(
                            manager, store, profile_slug, session_id, run_id, &req,
                            trace, run_source,
                        )
                        .await?;
                        merge_preloaded_skills(
                            &mut preloaded_skills,
                            req.preloaded_skills,
                            trace,
                            run_id,
                            session_id,
                            profile_slug,
                            run_source,
                        );
                        steered = true;
                    }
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
                    maybe_steer = steer_rx.recv() => {
                        if let Some(req) = maybe_steer {
                            persist_steer(
                                manager, store, profile_slug, session_id, run_id, &req,
                                trace, run_source,
                            )
                            .await?;
                            merge_preloaded_skills(
                                &mut preloaded_skills,
                                req.preloaded_skills,
                                trace,
                                run_id,
                                session_id,
                                profile_slug,
                                run_source,
                            );
                            steered = true;
                        }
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
            chat_span.record(
                "gen_ai.usage.cache_read.input_tokens",
                u.cache_read_tokens(),
            );
            chat_span.record(
                "gen_ai.usage.cache_creation.input_tokens",
                u.cache_creation_input_tokens,
            );
        }

        if let Err(err) = turn_stream_result {
            chat_span.record("error.type", "provider_error");
            chat_span.in_scope(|| {
                tracing::warn!(
                    event = "llm.turn.completed",
                    request_id = %req_id_str,
                    run_id = %run_id,
                    session_id = %session_id,
                    profile = %profile_slug,
                    user_id = %user_id_str,
                    source = %run_source,
                    provider = %provider_name,
                    model = %model_name,
                    turn = turn_num,
                    ttft_ms = ?turn_ttft_ms,
                    duration_ms = turn_duration_ms,
                    prompt_tokens = 0u64,
                    completion_tokens = 0u64,
                    total_tokens = 0u64,
                    cached_tokens = 0u64,
                    cache_read_input_tokens = 0u64,
                    cache_creation_input_tokens = 0u64,
                    finish_reason = "",
                    error_class = err.error_class(),
                    error = %err,
                    "llm.turn.completed"
                );
            });
            return Err(err);
        }

        if !cancelled {
            turns_count += 1;
            had_output = true;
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
                request_id = %req_id_str,
                run_id = %run_id,
                session_id = %session_id,
                profile = %profile_slug,
                user_id = %user_id_str,
                source = %run_source,
                provider = %provider_name,
                model = %model_name,
                turn = turn_num,
                ttft_ms = ?turn_ttft_ms,
                duration_ms = turn_duration_ms,
                prompt_tokens = turn_usage.as_ref().map(|u| u.prompt_tokens).unwrap_or(0),
                completion_tokens = turn_usage.as_ref().map(|u| u.completion_tokens).unwrap_or(0),
                total_tokens = turn_usage.as_ref().map(|u| u.total_tokens).unwrap_or(0),
                cached_tokens = turn_usage.as_ref().map(|u| u.cached_tokens).unwrap_or(0),
                cache_read_input_tokens = turn_usage.as_ref().map(|u| u.cache_read_input_tokens).unwrap_or(0),
                cache_creation_input_tokens = turn_usage.as_ref().map(|u| u.cache_creation_input_tokens).unwrap_or(0),
                finish_reason = ?turn_finish_reason,
                error_class = "",
                "llm.turn.completed"
            );
        });

        if let Some(ref u) = turn_usage {
            has_usage = true;
            total_usage.accumulate(u);
        }

        let mut assistant_parts = Vec::new();
        if !turn_thinking.is_empty() {
            assistant_parts.push(ContentPart::Thinking {
                text: turn_thinking,
            });
        }
        let mut media_attachment_ids: Vec<String> = Vec::new();
        if !turn_text.is_empty() {
            // Import any Hermes-style `MEDIA:<path>` directives the model
            // emitted, stripping them from the stored assistant text.
            let extracted = crate::attachments::extract_assistant_media_directives(
                store,
                &layout,
                session_id,
                &turn_text,
                &uploads_limits,
            )
            .await;
            if !extracted.cleaned_text.is_empty() {
                assistant_parts.push(ContentPart::Text {
                    text: extracted.cleaned_text,
                });
            }
            assistant_parts.extend(extracted.attachments);
            media_attachment_ids = extracted.attachment_ids;
        }

        let mut resolved_tool_calls = Vec::new();
        if !cancelled && !steered {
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
                    arguments: redact_tool_arguments(&tc.name, &args_val),
                });
                resolved_tool_calls.push((call_id, tc.name, args_val));
            }
        }

        if !assistant_parts.is_empty() {
            let committed = match store.insert_message(
                session_id,
                Some(run_id),
                MessageRole::Assistant,
                &assistant_parts,
                turn_usage.as_ref(),
            ) {
                Ok(committed) => committed,
                Err(err) => {
                    // The message never landed: drop the media rows/files so
                    // they are not orphaned.
                    cleanup_unlinked_media(store, &layout, &media_attachment_ids).await;
                    return Err(err);
                }
            };
            if !media_attachment_ids.is_empty() {
                store.link_attachments_to_message(
                    &media_attachment_ids,
                    session_id,
                    &committed.id,
                )?;
            }
            let (parts_count, chars) = parts_stats(&assistant_parts);
            tracing::info!(
                event = "message.committed",
                request_id = %req_id_str,
                run_id = %run_id,
                session_id = %session_id,
                profile = %profile_slug,
                user_id = %user_id_str,
                source = %run_source,
                message_id = %committed.id,
                role = "assistant",
                parts_count,
                chars,
                "message.committed"
            );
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
            had_output = true;
        }

        if steered {
            // Continue the same run with the steering message already in history.
            continue;
        }

        if !cancelled && !resolved_tool_calls.is_empty() && iteration + 1 == tool_iteration_limit {
            tool_cap_hit = true;
        }

        if cancelled || resolved_tool_calls.is_empty() {
            break;
        }

        // Execute requested tool calls in parallel waves and persist MessageRole::Tool
        // results in the original tool_call order.
        // shortcut: no concurrency cap on parallel tool waves, add a semaphore if models emit excessive batches.
        let mut tool_result_parts = Vec::with_capacity(resolved_tool_calls.len());
        let mut waves =
            partition_tool_waves(resolved_tool_calls, |(_, name, _)| is_serial_tool(name))
                .into_iter();
        let workspace_dir = layout.workspace_dir();
        while let Some(wave) = waves.next() {
            if cancel.is_cancelled() {
                cancelled = true;
                // Every resolved ToolCall needs a ToolResult, otherwise the
                // next provider call rejects the history as malformed.
                push_cancelled_tool_results(&mut tool_result_parts, wave.into_iter());
                for remaining_wave in waves {
                    push_cancelled_tool_results(&mut tool_result_parts, remaining_wave.into_iter());
                }
                break;
            }

            // Emit ToolStarted in original order before launching the wave so
            // clients see deterministic ordering and all tools flip to running at once.
            for (call_id, name, args_val) in &wave {
                emit_event(
                    manager,
                    store,
                    profile_slug,
                    session_id,
                    run_id,
                    RunEventKind::ToolStarted {
                        tool_call_id: call_id.clone(),
                        name: name.clone(),
                        arguments: redact_tool_arguments(name, args_val),
                    },
                )
                .await?;
            }

            let wave_futs = wave.into_iter().map(|(call_id, name, args_val)| {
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
                    let safe_args = redact_tool_arguments(&name, &args_val);
                    let args_clipped =
                        clip_trace_content(&safe_args.to_string(), MAX_CAPTURED_CONTENT_CHARS);
                    tool_span.in_scope(|| {
                        tracing::info!(
                            event = "gen_ai.tool.input",
                            tool_arguments = %args_clipped,
                            "gen_ai.tool.input"
                        );
                    });
                }

                let workspace_dir = workspace_dir.as_path();
                let cancel = cancel.clone();
                let registry = &registry;

                async move {
                    let tool_started = Instant::now();
                    let output = execute_single_tool(
                        manager,
                        store,
                        registry,
                        profile_slug,
                        workspace_dir,
                        session_id,
                        run_id,
                        &call_id,
                        &name,
                        args_val,
                        trace,
                        cancel,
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
                            request_id = %req_id_str,
                            run_id = %run_id,
                            session_id = %session_id,
                            profile = %profile_slug,
                            user_id = %user_id_str,
                            source = %run_source,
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
                        return Ok(None);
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

                    Ok::<Option<ContentPart>, ZhermexError>(Some(ContentPart::ToolResult {
                        tool_call_id: call_id,
                        content: output.content,
                        is_error: output.is_error,
                    }))
                }
            });

            let outcomes = futures::future::join_all(wave_futs).await;
            let mut session_deleted = false;
            for outcome in outcomes {
                match outcome? {
                    Some(part) => tool_result_parts.push(part),
                    None => session_deleted = true,
                }
            }
            if session_deleted {
                tracing::info!(
                    event = "run.cancelled",
                    request_id = %req_id_str,
                    run_id = %run_id,
                    session_id = %session_id,
                    profile = %profile_slug,
                    user_id = %user_id_str,
                    source = %run_source,
                    reason = "session_deleted",
                    partial_output = had_output,
                    turns = turns_count,
                    duration_ms = run_clock.elapsed().as_millis() as u64,
                    "run.cancelled"
                );
                return Ok(RunExecutionSummary {
                    status: "completed",
                    turns_count,
                    ttft_ms: first_ttft_ms,
                    usage: has_usage.then_some(total_usage),
                });
            }
        }

        if !tool_result_parts.is_empty() {
            let tool_msg = store.insert_message(
                session_id,
                Some(run_id),
                MessageRole::Tool,
                &tool_result_parts,
                None,
            )?;
            let (parts_count, chars) = parts_stats(&tool_result_parts);
            tracing::info!(
                event = "message.committed",
                request_id = %req_id_str,
                run_id = %run_id,
                session_id = %session_id,
                profile = %profile_slug,
                user_id = %user_id_str,
                source = %run_source,
                message_id = %tool_msg.id,
                role = "tool",
                parts_count,
                chars,
                "message.committed"
            );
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

        if cancelled || cancel.is_cancelled() {
            cancelled = true;
            break;
        }
    }

    if store.get_session(session_id)?.is_none() {
        tracing::info!(
            event = "run.cancelled",
            request_id = %req_id_str,
            run_id = %run_id,
            session_id = %session_id,
            profile = %profile_slug,
            user_id = %user_id_str,
            source = %run_source,
            reason = "session_deleted",
            partial_output = had_output,
            turns = turns_count,
            duration_ms = run_clock.elapsed().as_millis() as u64,
            "run.cancelled"
        );
        return Ok(RunExecutionSummary {
            status: "completed",
            turns_count,
            ttft_ms: first_ttft_ms,
            usage: has_usage.then_some(total_usage),
        });
    }

    // Steers that arrived after the last turn boundary are still persisted so
    // the user's message is never lost (the queue-drain path picks it up).
    while let Ok(req) = steer_rx.try_recv() {
        persist_steer(
            manager,
            store,
            profile_slug,
            session_id,
            run_id,
            &req,
            trace,
            run_source,
        )
        .await?;
    }

    let final_usage = has_usage.then_some(total_usage);
    let run_duration_ms = run_clock.elapsed().as_millis() as u64;
    if cancelled {
        tracing::info!(
            event = "run.cancelled",
            request_id = %req_id_str,
            run_id = %run_id,
            session_id = %session_id,
            profile = %profile_slug,
            user_id = %user_id_str,
            source = %run_source,
            reason = "user_cancelled",
            partial_output = had_output,
            turns = turns_count,
            duration_ms = run_duration_ms,
            "run.cancelled"
        );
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
        let _ = store.prune_run_deltas(session_id, run_id);
        Ok(RunExecutionSummary {
            status: "cancelled",
            turns_count,
            ttft_ms: first_ttft_ms,
            usage: final_usage,
        })
    } else if tool_cap_hit {
        let error = format!(
            "Tool iteration limit reached ({tool_iteration_limit}): the model was still requesting tool calls when the run stopped."
        );
        tracing::error!(
            event = "run.failed",
            request_id = %req_id_str,
            run_id = %run_id,
            session_id = %session_id,
            profile = %profile_slug,
            user_id = %user_id_str,
            source = %run_source,
            model = %model_name,
            error_class = "tool_iteration_limit",
            turns = turns_count,
            duration_ms = run_duration_ms,
            error = %error,
            "run.failed"
        );
        store.finish_run_with_metrics(
            run_id,
            "failed",
            Some(&error),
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
            RunEventKind::RunFailed { error },
        )
        .await?;
        let _ = store.prune_run_deltas(session_id, run_id);
        Ok(RunExecutionSummary {
            status: "failed",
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
        let _ = store.prune_run_deltas(session_id, run_id);
        Ok(RunExecutionSummary {
            status: "completed",
            turns_count,
            ttft_ms: first_ttft_ms,
            usage: final_usage,
        })
    }
}

fn cancelled_tool_result(tool_call_id: String) -> ContentPart {
    ContentPart::ToolResult {
        tool_call_id,
        content: "cancelled".to_string(),
        is_error: true,
    }
}

fn extract_attachment_ids(parts: &[ContentPart]) -> Vec<String> {
    parts
        .iter()
        .filter_map(|p| match p {
            ContentPart::Attachment { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect()
}

/// `(part count, total text chars)` of message parts for structured logs —
/// counts only textual content so no message text is ever logged.
fn parts_stats(parts: &[ContentPart]) -> (usize, usize) {
    (
        parts.len(),
        parts
            .iter()
            .map(|p| match p {
                ContentPart::Text { text } | ContentPart::Thinking { text } => text.chars().count(),
                ContentPart::ToolResult { content, .. } => content.chars().count(),
                _ => 0,
            })
            .sum(),
    )
}

/// Tools that mutate shared profile-wide state (config/MCP/memory/session row)
/// run as a serial barrier so sibling calls in the same turn cannot race on
/// read-modify-write or hit a torn-down MCP server / deleted session.
fn is_serial_tool(name: &str) -> bool {
    matches!(
        name,
        "config_patch"
            | "mcp_reload"
            | "memory_write"
            | "session_manage"
            | "request_secret"
            | "secret_manage"
            | "skill_manage"
    )
}

/// Partition a turn's tool calls into consecutive execution waves: non-serial
/// calls run concurrently as a single wave, while each serial barrier runs alone.
fn partition_tool_waves<T, F>(calls: Vec<T>, is_serial: F) -> Vec<Vec<T>>
where
    F: Fn(&T) -> bool,
{
    let mut waves: Vec<Vec<T>> = Vec::new();
    let mut current: Vec<T> = Vec::new();
    for call in calls {
        if is_serial(&call) {
            if !current.is_empty() {
                waves.push(std::mem::take(&mut current));
            }
            waves.push(vec![call]);
        } else {
            current.push(call);
        }
    }
    if !current.is_empty() {
        waves.push(current);
    }
    waves
}

fn push_cancelled_tool_results(
    out: &mut Vec<ContentPart>,
    remaining: impl Iterator<Item = (String, String, serde_json::Value)>,
) {
    for (call_id, _, _) in remaining {
        out.push(cancelled_tool_result(call_id));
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
    trace: &RunTraceContext,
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
        request_id: trace.request_id.clone(),
        user_id: trace.user_id.clone(),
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

fn long_run_notification_content(
    session_title: &str,
    elapsed: Duration,
    error: Option<&str>,
) -> (String, String) {
    if let Some(err) = error {
        (
            format!("Zhermex failed: {session_title}"),
            err.chars().take(240).collect(),
        )
    } else {
        (
            format!("Zhermex finished: {session_title}"),
            format!("Completed in {}s", elapsed.as_secs()),
        )
    }
}

#[allow(clippy::too_many_arguments)]
async fn maybe_notify_long_run(
    state: &AppState,
    profile_cfg: &ProfileConfig,
    session_title: &str,
    elapsed: Duration,
    error: Option<&str>,
    trace: &RunTraceContext,
    profile_slug: &str,
    session_id: &str,
    run_id: &str,
    run_source: &str,
    had_live_activity: bool,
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
    let (notifier_cfg, server_cfg) = {
        let global = state.config.read().await;
        (
            global.notifiers.get(notifier_name).cloned(),
            global.server.clone(),
        )
    };
    let Some(raw_cfg) = notifier_cfg else {
        return;
    };
    // A registered Live Activity already sends the alerting update; avoid a
    // duplicate APNs banner. Other notifiers (Bark/webhook) still fire.
    if had_live_activity && raw_cfg.kind == NotifierKind::Apns {
        tracing::debug!(
            event = "notification.skipped",
            run_id = %run_id,
            session_id = %session_id,
            profile = %profile_slug,
            reason = "live_activity",
            "notification.skipped"
        );
        return;
    }
    let secret_provider = state.profile_store(profile_slug).await.ok().and_then(|st| {
        build_secret_provider(&profile_cfg.tools.secrets, &st)
            .ok()
            .flatten()
    });
    let cfg = resolve_notifier_config_secrets(secret_provider.as_deref(), &raw_cfg).await;

    let req_id = trace.request_id.as_deref().unwrap_or("");
    let user_id = trace.user_id.as_deref().unwrap_or("");
    let url = cfg.build_session_url(&server_cfg, session_id, profile_slug);

    let (title, body) = long_run_notification_content(session_title, elapsed, error);
    let msg = Notification {
        title,
        body,
        url,
        group: Some("Zhermex".to_string()),
    };

    let started = Instant::now();
    let target = zhermex_tools::notify::NotifyTarget {
        global_store: &state.global_store,
        user_id: trace.user_id.as_deref(),
        profile_slug,
    };
    match zhermex_tools::notify::send_notification_checked(&cfg, msg, Some(&target)).await {
        Ok((notifier_kind, status)) => {
            tracing::info!(
                event = "notification.sent",
                request_id = %req_id,
                run_id = %run_id,
                session_id = %session_id,
                profile = %profile_slug,
                user_id = %user_id,
                source = %run_source,
                notifier = %notifier_name,
                notifier_kind = %notifier_kind,
                trigger = "long_run",
                status,
                duration_ms = started.elapsed().as_millis() as u64,
                "notification.sent"
            );
        }
        Err(err) => {
            tracing::warn!(
                event = "notification.failed",
                request_id = %req_id,
                run_id = %run_id,
                session_id = %session_id,
                profile = %profile_slug,
                user_id = %user_id,
                source = %run_source,
                notifier = %notifier_name,
                trigger = "long_run",
                error_class = err.error_class(),
                status = 0u16,
                duration_ms = started.elapsed().as_millis() as u64,
                error = %err,
                "notification.failed"
            );
        }
    }
}

/// Merges additional preloaded skills introduced mid-run (via steering) while
/// preserving deduplication and the combined `MAX_PRELOADED_SKILLS_TOTAL_BYTES`
/// cap, emitting a `skill.preloaded` log for each newly added skill.
fn merge_preloaded_skills(
    existing: &mut Vec<PreloadedSkill>,
    incoming: Vec<PreloadedSkill>,
    trace: &RunTraceContext,
    run_id: &str,
    session_id: &str,
    profile_slug: &str,
    run_source: &str,
) {
    let mut total_bytes: usize = existing.iter().map(|s| s.content.len()).sum();
    let req_id_str = trace.request_id.as_deref().unwrap_or("");
    let user_id_str = trace.user_id.as_deref().unwrap_or("");
    for skill in incoming {
        if existing.iter().any(|s| s.slug == skill.slug) {
            continue;
        }
        let next_total = total_bytes.saturating_add(skill.content.len());
        if next_total > MAX_PRELOADED_SKILLS_TOTAL_BYTES {
            continue;
        }
        total_bytes = next_total;
        tracing::info!(
            event = "skill.preloaded",
            request_id = %req_id_str,
            run_id = %run_id,
            session_id = %session_id,
            profile = %profile_slug,
            user_id = %user_id_str,
            source = %run_source,
            skill_slug = %skill.slug,
            size_bytes = skill.content.len(),
            "skill.preloaded"
        );
        existing.push(skill);
    }
}

/// Persists a steering user message and emits the convergence events. Called
/// from the run loop when a steer request reaches a turn boundary.
#[allow(clippy::too_many_arguments)]
async fn persist_steer(
    manager: &RunManager,
    store: &ProfileStore,
    profile_slug: &str,
    session_id: &str,
    run_id: &str,
    req: &SteerRequest,
    trace: &RunTraceContext,
    run_source: &str,
) -> Result<()> {
    let req_id = trace.request_id.as_deref().unwrap_or("");
    let user_id = trace.user_id.as_deref().unwrap_or("");
    let (parts_count, chars) = parts_stats(&req.parts);
    let msg = store.insert_message_with_id(
        &req.message_id,
        session_id,
        Some(run_id),
        MessageRole::User,
        &req.parts,
        None,
    )?;
    tracing::info!(
        event = "run.steered",
        phase = "applied",
        request_id = %req_id,
        run_id = %run_id,
        session_id = %session_id,
        profile = %profile_slug,
        user_id = %user_id,
        source = %run_source,
        parts_count,
        chars,
        "run.steered"
    );
    tracing::info!(
        event = "message.committed",
        request_id = %req_id,
        run_id = %run_id,
        session_id = %session_id,
        profile = %profile_slug,
        user_id = %user_id,
        source = %run_source,
        message_id = %msg.id,
        role = "user",
        parts_count,
        chars,
        "message.committed"
    );
    let attachment_ids = extract_attachment_ids(&req.parts);
    if !attachment_ids.is_empty() {
        store.link_attachments_to_message(&attachment_ids, session_id, &msg.id)?;
    }
    emit_event(
        manager,
        store,
        profile_slug,
        session_id,
        run_id,
        RunEventKind::RunSteered {
            message_id: msg.id.clone(),
        },
    )
    .await?;
    emit_event(
        manager,
        store,
        profile_slug,
        session_id,
        run_id,
        RunEventKind::MessageCommitted {
            message_id: msg.id,
            role: MessageRole::User,
        },
    )
    .await?;
    Ok(())
}

/// Dequeues the first queued message of the session and starts a new run with
/// it. `Ok(false)` means nothing to drain or a run is already active. On start
/// failure the message is put back at the front of the queue.
async fn drain_session_queue(
    manager: &RunManager,
    state: &AppState,
    store: &ProfileStore,
    profile_slug: &str,
    session_id: &str,
    trace: &RunTraceContext,
) -> Result<bool> {
    if manager.is_session_running(profile_slug, session_id).await {
        return Ok(false);
    }
    let Some(queued) = store.dequeue_first_queued(session_id)? else {
        return Ok(false);
    };
    let req_id = trace.request_id.as_deref().unwrap_or("");
    let user_id = trace.user_id.as_deref().unwrap_or("");
    tracing::info!(
        event = "message.dequeued",
        reason = "dispatched",
        queued_id = %queued.id,
        request_id = %req_id,
        session_id = %session_id,
        profile = %profile_slug,
        user_id = %user_id,
        "message.dequeued"
    );
    // Box::pin breaks the future-type recursion: this function is awaited from
    // the completion task spawned by start_user_message_run_traced itself.
    let started = Box::pin(manager.start_user_message_run_inner(
        state.clone(),
        profile_slug.to_string(),
        session_id.to_string(),
        queued.parts.clone(),
        queued.skills.clone(),
        trace.clone(),
        "queue_drain",
    ))
    .await;
    match started {
        Ok((run, _)) => {
            let _ = emit_event(
                manager,
                store,
                profile_slug,
                session_id,
                &run.id,
                RunEventKind::MessageDequeued {
                    message_id: queued.id.clone(),
                    position: queued.position,
                },
            )
            .await;
            if store.list_queued_messages(session_id)?.is_empty() {
                let _ = emit_event(
                    manager,
                    store,
                    profile_slug,
                    session_id,
                    &run.id,
                    RunEventKind::QueueDrained {
                        message_id: queued.id,
                        position: queued.position,
                    },
                )
                .await;
            }
            Ok(true)
        }
        Err(err) => {
            // The session row (and its queue) may be gone after a delete.
            if store.get_session(session_id)?.is_some() {
                store.enqueue_message_front_with_skills(
                    session_id,
                    &queued.parts,
                    &queued.skills,
                )?;
                tracing::info!(
                    event = "message.queued",
                    reason = "dispatch_failed",
                    position = "front",
                    queued_id = %queued.id,
                    request_id = %req_id,
                    session_id = %session_id,
                    profile = %profile_slug,
                    user_id = %user_id,
                    "message.queued"
                );
            }
            Err(err)
        }
    }
}

/// Explicit "Send queued" action exposed by the API.
pub async fn drain_session_queue_now(
    state: &AppState,
    profile_slug: &str,
    session_id: &str,
) -> Result<bool> {
    drain_session_queue_now_traced(state, profile_slug, session_id, RunTraceContext::default())
        .await
}

pub async fn drain_session_queue_now_traced(
    state: &AppState,
    profile_slug: &str,
    session_id: &str,
    trace: RunTraceContext,
) -> Result<bool> {
    let store = state.profile_store(profile_slug).await?;
    if store.get_session(session_id)?.is_none() {
        return Err(ZhermexError::NotFound(format!(
            "session '{session_id}' not found"
        )));
    }
    drain_session_queue(
        &state.run_manager,
        state,
        &store,
        profile_slug,
        session_id,
        &trace,
    )
    .await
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

pub(crate) async fn emit_event(
    manager: &RunManager,
    store: &ProfileStore,
    profile_slug: &str,
    session_id: &str,
    run_id: &str,
    kind: RunEventKind,
) -> Result<SessionEvent> {
    let _guard = manager
        .emit_lock((profile_slug.to_string(), session_id.to_string()))
        .await;
    let event = store.append_session_event(run_id, session_id, kind)?;
    if let Some(activity) = activity_of(&event.kind) {
        let key = (profile_slug.to_string(), session_id.to_string());
        let mut activities = manager.activities.write().await;
        if activities.get(&key) != Some(&activity) {
            activities.insert(key, activity);
            drop(activities);
            manager
                .publish_activity(profile_slug, session_id, true, Some(activity))
                .await;
        }
    }
    let tx = manager.sender(profile_slug, session_id).await;
    let _ = tx.send(event.clone());
    manager
        .notify_live_activity_event(run_id, &event.kind)
        .await;
    Ok(event)
}

async fn broadcast_ephemeral_event(
    manager: &RunManager,
    profile_slug: &str,
    session_id: &str,
    run_id: &str,
    kind: RunEventKind,
) {
    // seq 0 marks a non-persisted event: the SSE stream forwards it without an
    // id and without moving the replay cursor, so it cannot collide with the
    // next persisted seq.
    let event = SessionEvent {
        seq: 0,
        run_id: run_id.to_string(),
        session_id: session_id.to_string(),
        timestamp: Utc::now().to_rfc3339(),
        kind,
    };
    let _guard = manager
        .emit_lock((profile_slug.to_string(), session_id.to_string()))
        .await;
    manager
        .notify_live_activity_event(run_id, &event.kind)
        .await;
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
        self.manager
            .drop_session_channel(profile_slug, target_session_id)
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
    run_source: &'static str,
    req_id: String,
    user_id: String,
    first_user_text: String,
    placeholder_title: String,
) {
    let started = Instant::now();
    // Emits the `session.auto_title` event with the given outcome and returns
    // from the whole task (every path funnels here so no outcome is unlogged).
    macro_rules! done {
        ($level:ident, $outcome:literal, $error_class:expr, error = $err:expr) => {{
            let duration_ms = started.elapsed().as_millis() as u64;
            tracing::$level!(
                event = "session.auto_title",
                request_id = %req_id,
                run_id = %run_id,
                session_id = %session_id,
                profile = %profile_slug,
                user_id = %user_id,
                source = %run_source,
                outcome = $outcome,
                model = %model_name,
                error_class = $error_class,
                duration_ms,
                error = %$err,
                "session.auto_title"
            );
            return;
        }};
        ($level:ident, $outcome:literal, $error_class:expr) => {{
            let duration_ms = started.elapsed().as_millis() as u64;
            tracing::$level!(
                event = "session.auto_title",
                request_id = %req_id,
                run_id = %run_id,
                session_id = %session_id,
                profile = %profile_slug,
                user_id = %user_id,
                source = %run_source,
                outcome = $outcome,
                model = %model_name,
                error_class = $error_class,
                duration_ms,
                "session.auto_title"
            );
            return;
        }};
    }

    let secret_provider = build_secret_provider(&profile_cfg.tools.secrets, &store)
        .ok()
        .flatten();
    let provider = match resolve_provider(&state, &profile_cfg, secret_provider.as_deref()).await {
        Ok(p) => p,
        Err(err) => {
            done!(warn, "provider_error", err.error_class(), error = err);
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
            done!(warn, "llm_error", err.error_class(), error = err);
        }
        Err(_) => {
            done!(warn, "timeout", "timeout");
        }
    };

    if generated.is_empty() {
        done!(warn, "empty_title", "");
    }
    if generated == placeholder_title {
        done!(warn, "skipped", "");
    }

    // Never overwrite a manual user rename or an explicit agent rename that happened
    // while title generation was in flight.
    let Ok(Some(current)) = store.get_session(&session_id) else {
        done!(warn, "skipped", "");
    };
    if current.title != placeholder_title && current.title != "New chat" {
        done!(warn, "skipped", "");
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
        done!(info, "updated", "");
    }
    done!(warn, "skipped", "");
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

pub(crate) async fn resolve_provider(
    state: &AppState,
    profile_cfg: &ProfileConfig,
    secret_provider: Option<&dyn SecretProvider>,
) -> Result<Arc<dyn LlmProvider>> {
    if let Some(override_provider) = state.provider_override() {
        return Ok(override_provider);
    }

    let provider_name = profile_cfg.model.provider.clone();
    let raw_cfg = {
        let global_cfg = state.config.read().await;
        global_cfg
            .providers
            .get(&provider_name)
            .cloned()
            .ok_or_else(|| {
                ZhermexError::Config(format!(
                    "provider '{provider_name}' is not configured in config.yaml"
                ))
            })?
    };
    let resolved_cfg = resolve_provider_config_secrets(secret_provider, &raw_cfg).await;

    state
        .get_or_build_provider(&provider_name, &resolved_cfg)
        .await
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
    compact_session_now_traced(state, profile_slug, session_id, RunTraceContext::default()).await
}

pub async fn compact_session_now_traced(
    state: &AppState,
    profile_slug: &str,
    session_id: &str,
    trace: RunTraceContext,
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
        .or_else(|| find_safe_compaction_split(active_records, 2))
    else {
        let req_id = trace.request_id.as_deref().unwrap_or("");
        let user_id = trace.user_id.as_deref().unwrap_or("");
        tracing::info!(
            event = "context.compaction.skipped",
            request_id = %req_id,
            run_id = "",
            session_id = %session_id,
            profile = %profile_slug,
            user_id = %user_id,
            source = "chat",
            mode = "manual",
            reason = "no_safe_split",
            estimated_tokens = 0usize,
            threshold_tokens = 0usize,
            "context.compaction.skipped"
        );
        return Ok(CompactionOutcome {
            compacted: false,
            compacted_messages: 0,
            summary: session.summary,
            summary_through_message_id: session.summary_through_message_id,
        });
    };

    let layout = state.home.profile(profile_slug)?;
    let profile_cfg = ProfileConfig::load_or_create(&layout.config_path())?;
    let secret_provider = build_secret_provider(&profile_cfg.tools.secrets, &store)
        .ok()
        .flatten();
    let provider = resolve_provider(state, &profile_cfg, secret_provider.as_deref()).await?;
    let model_name = session
        .model_override
        .clone()
        .unwrap_or_else(|| profile_cfg.model.name.clone());
    let threshold_tokens =
        resolve_compaction_threshold(&profile_cfg, provider.as_ref(), &model_name).await;
    let uploads_limits = state.config.read().await.uploads;
    let compactions = store.list_session_compactions(session_id)?;
    let estimated_tokens = estimate_session_context_tokens_from_messages(
        state,
        &layout,
        &store,
        &session,
        &history_records,
        &compactions,
        &uploads_limits,
    )?;

    let req_id = trace.request_id.as_deref().unwrap_or("");
    let user_id = trace.user_id.as_deref().unwrap_or("");
    tracing::info!(
        event = "context.compaction.started",
        request_id = %req_id,
        run_id = "",
        session_id = %session_id,
        profile = %profile_slug,
        user_id = %user_id,
        source = "chat",
        mode = "manual",
        model = %model_name,
        messages_to_compact = split,
        estimated_tokens,
        threshold_tokens,
        "context.compaction.started"
    );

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
    let new_summary = match summarize_messages_with_llm(
        provider.as_ref(),
        &model_name,
        session_id,
        session.summary.as_deref(),
        &active_records[..split],
        &cancel,
    )
    .instrument(compact_span.clone())
    .await
    {
        Ok(summary) => summary,
        Err(err) => {
            let duration_ms = compact_started.elapsed().as_millis() as u64;
            compact_span.record("duration_ms", duration_ms);
            tracing::warn!(
                event = "context.compaction.failed",
                request_id = %req_id,
                run_id = "",
                session_id = %session_id,
                profile = %profile_slug,
                user_id = %user_id,
                source = "chat",
                mode = "manual",
                error_class = err.error_class(),
                duration_ms,
                error = %err,
                "context.compaction.failed"
            );
            return Err(err);
        }
    };
    let compact_duration_ms = compact_started.elapsed().as_millis() as u64;
    compact_span.record("duration_ms", compact_duration_ms);

    if new_summary.trim().is_empty() {
        tracing::info!(
            event = "context.compaction.skipped",
            request_id = %req_id,
            run_id = "",
            session_id = %session_id,
            profile = %profile_slug,
            user_id = %user_id,
            source = "chat",
            mode = "manual",
            reason = "empty_summary",
            model = %model_name,
            estimated_tokens,
            threshold_tokens,
            "context.compaction.skipped"
        );
        return Ok(CompactionOutcome {
            compacted: false,
            compacted_messages: 0,
            summary: session.summary,
            summary_through_message_id: session.summary_through_message_id,
        });
    }

    let summary_chars = new_summary.chars().count();
    compact_span.record("summary_chars", summary_chars);
    let through_id = active_records[split - 1].id.clone();
    let after_id = active_records
        .last()
        .map(|m| m.id.clone())
        .unwrap_or_else(|| through_id.clone());
    store.update_session_summary(session_id, &new_summary, &through_id)?;
    let _ = store.record_session_compaction(
        session_id,
        &after_id,
        &through_id,
        split,
        summary_chars,
        "manual",
    );
    tracing::info!(
        event = "context.compaction.completed",
        request_id = %req_id,
        run_id = "",
        session_id = %session_id,
        profile = %profile_slug,
        user_id = %user_id,
        source = "chat",
        mode = "manual",
        model = %model_name,
        compacted_messages = split,
        summary_chars,
        duration_ms = compact_duration_ms,
        "context.compaction.completed"
    );

    Ok(CompactionOutcome {
        compacted: true,
        compacted_messages: split,
        summary: Some(new_summary),
        summary_through_message_id: Some(through_id),
    })
}

/// Estimates the session's active context tokens reusing already-loaded
/// messages and compaction records — using the same logic as auto-compaction
/// (post-compaction provider `prompt_tokens` + delta when available, else
/// heuristic over system prompt, summary, active history and builtin tools).
pub(crate) fn estimate_session_context_tokens_from_messages(
    state: &AppState,
    layout: &ProfileLayout,
    store: &ProfileStore,
    session: &SessionRecord,
    messages: &[MessageRecord],
    compactions: &[SessionCompactionRecord],
    uploads: &UploadsConfig,
) -> Result<usize> {
    let active = slice_active_history(messages, session.summary_through_message_id.as_deref());
    let latest_after_id = compactions.last().map(|c| c.after_message_id.as_str());
    if let Some(anchored) = estimate_anchored_context_tokens(
        active,
        uploads,
        session.summary.is_some(),
        latest_after_id,
    ) {
        return Ok(anchored);
    }

    let profile_cfg = ProfileConfig::load_or_create(&layout.config_path())?;
    let history = active.iter().map(MessageRecord::to_chat_message).collect();
    let msgs = ContextBuilder::new(layout, &profile_cfg)
        .build_messages_with_summary(session.summary.as_deref(), history)?;
    // Pure in-memory builtin schemas (no MCP spawning on GET /sessions/{id}).
    let registry = build_builtin_registry(
        state.home.clone(),
        layout.clone(),
        state.config.clone(),
        profile_cfg,
        store.clone(),
        Some(state.global_store.clone()),
        None,
        None,
        None,
        SecretRuntime::default(),
    );
    Ok(estimate_messages_tokens(&msgs, uploads)
        .saturating_add(estimate_tools_tokens(&registry.definitions())))
}

/// Anchors context size on the latest post-compaction assistant message with
/// real provider `prompt_tokens`, adding only the estimated delta since that
/// turn (that assistant's serialized output + any later messages).
fn estimate_anchored_context_tokens(
    active_records: &[MessageRecord],
    uploads: &UploadsConfig,
    has_summary: bool,
    latest_compaction_after_id: Option<&str>,
) -> Option<usize> {
    let start_idx = match latest_compaction_after_id {
        Some(after_id) => active_records
            .iter()
            .position(|m| m.id == after_id)
            .map(|pos| pos + 1)?,
        // Legacy compacted session without a `session_compactions` record:
        // avoid pre-compaction usage poisoning from kept recent messages.
        None if has_summary => return None,
        None => 0,
    };

    let (offset, anchor) =
        active_records[start_idx..]
            .iter()
            .enumerate()
            .rev()
            .find(|(_, m)| {
                m.role == MessageRole::Assistant
                    && m.usage.as_ref().is_some_and(|u| u.prompt_tokens > 0)
            })?;

    let anchor_idx = start_idx + offset;
    let base = anchor
        .usage
        .as_ref()
        .map(|u| u.prompt_tokens as usize)
        .unwrap_or(0);
    let delta: usize = active_records[anchor_idx..]
        .iter()
        .map(|r| estimate_message_tokens(&r.to_chat_message(), uploads))
        .sum();
    Some(base.saturating_add(delta))
}

/// Estimates the token count of the next LLM prompt: prefers real provider
/// `prompt_tokens` from the latest post-compaction assistant turn + delta,
/// falling back to the full heuristic over `messages` + `tools`.
pub(crate) fn estimate_active_context_tokens(
    messages: &[ChatMessage],
    active_records: &[MessageRecord],
    tools: &[ToolDefinition],
    uploads: &UploadsConfig,
    has_summary: bool,
    latest_compaction_after_id: Option<&str>,
) -> usize {
    if let Some(anchored) = estimate_anchored_context_tokens(
        active_records,
        uploads,
        has_summary,
        latest_compaction_after_id,
    ) {
        return anchored;
    }
    estimate_messages_tokens(messages, uploads).saturating_add(estimate_tools_tokens(tools))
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

/// Picks the compaction split index for auto-compaction: prefers keeping
/// `COMPACTION_KEEP_RECENT_MESSAGES` (6) recent messages, falling back to
/// fewer kept messages (4, 2, 1) when a short history already exceeds the
/// token threshold (e.g. huge tool outputs or inlined attachments).
pub(crate) fn find_auto_compaction_split(active: &[MessageRecord]) -> Option<usize> {
    for keep in [COMPACTION_KEEP_RECENT_MESSAGES, 4, 2, 1] {
        if let Some(split) = find_safe_compaction_split(active, keep) {
            return Some(split);
        }
    }
    None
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

/// Best-effort removal of assistant media attachments whose message commit
/// failed: delete each unattached DB row and its backing file.
async fn cleanup_unlinked_media(store: &ProfileStore, layout: &ProfileLayout, ids: &[String]) {
    if ids.is_empty() {
        return;
    }
    let uploads_dir = layout.uploads_dir();
    for id in ids {
        if let Ok(Some(rec)) = store.delete_unattached_attachment(id) {
            let _ = tokio::fs::remove_file(uploads_dir.join(&rec.storage_name)).await;
        }
    }
}

pub(crate) fn estimate_tools_tokens(tools: &[ToolDefinition]) -> usize {
    tools
        .iter()
        .map(|t| (t.name.len() + t.description.len() + t.parameters.to_string().len()) / 4 + 16)
        .sum()
}

pub(crate) fn estimate_messages_tokens(messages: &[ChatMessage], uploads: &UploadsConfig) -> usize {
    messages
        .iter()
        .map(|m| estimate_message_tokens(m, uploads))
        .sum()
}

fn estimate_message_tokens(msg: &ChatMessage, uploads: &UploadsConfig) -> usize {
    let mut tokens = 4usize;
    let mut remaining_inline_budget = uploads.max_inline_total_bytes;
    for part in &msg.parts {
        tokens += match part {
            // Reasoning/thinking parts are never serialized back to the LLM.
            ContentPart::Thinking { .. } => 0,
            ContentPart::Text { text } => text.len() / 4 + 2,
            ContentPart::ToolResult { content, .. } => content.len() / 4 + 4,
            ContentPart::ToolCall {
                name, arguments, ..
            } => (name.len() + arguments.to_string().len()) / 4 + 8,
            ContentPart::ImageUrl { .. } => 1000,
            ContentPart::EmbedUrl { url } => url.len() / 4 + 8,
            ContentPart::Attachment {
                mime_type,
                size_bytes,
                ..
            } => {
                if msg.role == MessageRole::Assistant {
                    // Hydrates to a short `[Attached media: ...]` marker.
                    24
                } else if crate::attachments::is_safe_inline_image(mime_type) {
                    1000
                } else if *size_bytes <= uploads.max_inline_text_bytes
                    && *size_bytes <= remaining_inline_budget
                {
                    remaining_inline_budget -= *size_bytes;
                    (*size_bytes as usize) / 4 + 32
                } else {
                    48
                }
            }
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
                ContentPart::EmbedUrl { url } => {
                    if !snippet.is_empty() {
                        snippet.push('\n');
                    }
                    snippet.push_str(&format!("[embedded URL: {url}]"));
                }
                ContentPart::Attachment {
                    filename,
                    mime_type,
                    size_bytes,
                    ..
                } => {
                    if !snippet.is_empty() {
                        snippet.push('\n');
                    }
                    snippet.push_str(&format!(
                        "[attachment: {filename} ({mime_type}, {size_bytes} bytes)]"
                    ));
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
            profile_slug: None,
        }
    }

    #[test]
    fn cron_sessions_skip_the_long_run_notification() {
        assert!(is_cron_session(Some(&session("cron", Some("c1")))));
        assert!(is_cron_session(Some(&session("cron", None))));
        assert!(!is_cron_session(Some(&session("web", None))));
        assert!(!is_cron_session(None));
    }

    #[test]
    fn cancelled_tool_calls_are_filled_with_error_results() {
        let mut parts = vec![cancelled_tool_result("call_0".to_string())];
        let remaining = vec![
            ("call_1".to_string(), "a".to_string(), serde_json::json!({})),
            ("call_2".to_string(), "b".to_string(), serde_json::json!({})),
        ];
        push_cancelled_tool_results(&mut parts, remaining.into_iter());

        let ids: Vec<_> = parts
            .iter()
            .map(|p| match p {
                ContentPart::ToolResult {
                    tool_call_id,
                    content,
                    is_error,
                } => {
                    assert_eq!(content, "cancelled");
                    assert!(is_error);
                    tool_call_id.as_str()
                }
                _ => panic!("expected a ToolResult"),
            })
            .collect();
        assert_eq!(ids, vec!["call_0", "call_1", "call_2"]);
    }

    #[test]
    fn partition_tool_waves_groups_parallel_and_isolates_serial_barriers() {
        assert!(partition_tool_waves::<&str, _>(vec![], |n| is_serial_tool(n)).is_empty());

        let parallel_only = partition_tool_waves(
            vec![
                "read_file",
                "web_search",
                "terminal",
                "mcp__donsetch__search",
            ],
            |n| is_serial_tool(n),
        );
        assert_eq!(
            parallel_only,
            vec![vec![
                "read_file",
                "web_search",
                "terminal",
                "mcp__donsetch__search",
            ]]
        );

        let mixed = partition_tool_waves(
            vec![
                "read_file",
                "search_files",
                "config_patch",
                "mcp_reload",
                "web_fetch",
                "memory_write",
                "session_manage",
                "terminal",
            ],
            |n| is_serial_tool(n),
        );
        assert_eq!(
            mixed,
            vec![
                vec!["read_file", "search_files"],
                vec!["config_patch"],
                vec!["mcp_reload"],
                vec!["web_fetch"],
                vec!["memory_write"],
                vec!["session_manage"],
                vec!["terminal"],
            ]
        );
    }

    fn make_record(
        id: &str,
        role: MessageRole,
        parts: Vec<ContentPart>,
        prompt_tokens: Option<u64>,
    ) -> MessageRecord {
        MessageRecord {
            id: id.to_string(),
            session_id: "s".to_string(),
            run_id: None,
            role,
            parts,
            usage: prompt_tokens.map(|p| TokenUsage {
                prompt_tokens: p,
                completion_tokens: 50,
                total_tokens: p + 50,
                ..Default::default()
            }),
            created_at: String::new(),
        }
    }

    #[test]
    fn estimate_message_tokens_skips_thinking_and_counts_inline_text_attachments() {
        let uploads = UploadsConfig::default();
        let thinking_only = ChatMessage {
            role: MessageRole::Assistant,
            parts: vec![ContentPart::Thinking {
                text: "a".repeat(40_000),
            }],
        };
        assert_eq!(estimate_message_tokens(&thinking_only, &uploads), 4);

        let text_file = ChatMessage {
            role: MessageRole::User,
            parts: vec![ContentPart::Attachment {
                id: "att1".to_string(),
                filename: "notes.txt".to_string(),
                mime_type: "text/plain".to_string(),
                size_bytes: 16_000,
            }],
        };
        assert!(estimate_message_tokens(&text_file, &uploads) >= 4_000);

        // Files larger than max_inline_text_bytes are not inlined, so they only cost the path note.
        let large_bin = ChatMessage {
            role: MessageRole::User,
            parts: vec![ContentPart::Attachment {
                id: "att2".to_string(),
                filename: "dump.bin".to_string(),
                mime_type: "application/octet-stream".to_string(),
                size_bytes: 2_000_000,
            }],
        };
        assert_eq!(estimate_message_tokens(&large_bin, &uploads), 52);
    }

    #[test]
    fn estimate_active_context_anchors_post_compaction_and_avoids_stale_usage() {
        let uploads = UploadsConfig::default();
        let tools = vec![ToolDefinition {
            name: "read_file".to_string(),
            description: "Reads a file from disk".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": { "path": { "type": "string" } }
            }),
        }];
        let pre_msg = make_record(
            "m1",
            MessageRole::Assistant,
            vec![ContentPart::Text {
                text: "old reply".to_string(),
            }],
            Some(95_000),
        );
        let trigger_user = make_record(
            "m2",
            MessageRole::User,
            vec![ContentPart::Text {
                text: "next question".to_string(),
            }],
            None,
        );
        let post_assistant = make_record(
            "m3",
            MessageRole::Assistant,
            vec![ContentPart::Text {
                text: "fresh reply".to_string(),
            }],
            Some(12_000),
        );
        let follow_up = make_record(
            "m4",
            MessageRole::User,
            vec![ContentPart::Text {
                text: "x".repeat(400),
            }],
            None,
        );

        let sys_msg = ChatMessage {
            role: MessageRole::System,
            parts: vec![ContentPart::Text {
                text: "system".to_string(),
            }],
        };

        // 1. Before compaction: anchors on m1's real prompt_tokens (95k) + delta.
        let pre_active = vec![pre_msg.clone(), trigger_user.clone()];
        let pre_msgs: Vec<ChatMessage> = std::iter::once(sys_msg.clone())
            .chain(pre_active.iter().map(MessageRecord::to_chat_message))
            .collect();
        let est =
            estimate_active_context_tokens(&pre_msgs, &pre_active, &tools, &uploads, false, None);
        assert!(est > 95_000 && est < 95_200, "got {est}");

        // 2. Immediately after compaction at m2: m1 is pre-compaction, so MUST NOT reuse 95k!
        let est_after = estimate_active_context_tokens(
            &pre_msgs,
            &pre_active,
            &tools,
            &uploads,
            true,
            Some("m2"),
        );
        assert!(
            est_after < 500,
            "stale pre-compaction usage leaked: {est_after}"
        );
        assert!(est_after > estimate_messages_tokens(&pre_msgs, &uploads));

        // 3. After a post-compaction assistant turn (m3 = 12k): anchors on m3 + delta(m3, m4).
        let post_active = vec![pre_msg, trigger_user, post_assistant, follow_up];
        let post_msgs: Vec<ChatMessage> = std::iter::once(sys_msg)
            .chain(post_active.iter().map(MessageRecord::to_chat_message))
            .collect();
        let est_post = estimate_active_context_tokens(
            &post_msgs,
            &post_active,
            &tools,
            &uploads,
            true,
            Some("m2"),
        );
        assert!(est_post > 12_100 && est_post < 12_300, "got {est_post}");
    }

    #[test]
    fn find_auto_compaction_split_handles_short_tool_heavy_histories() {
        let records = vec![
            make_record("u1", MessageRole::User, vec![], None),
            make_record("a1", MessageRole::Assistant, vec![], None),
            make_record("t1", MessageRole::Tool, vec![], None),
            make_record("a2", MessageRole::Assistant, vec![], None),
            make_record("u2", MessageRole::User, vec![], None),
        ];
        // With only 5 messages, keeping 6 fails, but auto-compaction falls back
        // to keeping 2 recent messages [a2, u2] and compacting [u1, a1, t1].
        assert_eq!(
            find_safe_compaction_split(&records, COMPACTION_KEEP_RECENT_MESSAGES),
            None
        );
        assert_eq!(find_auto_compaction_split(&records), Some(3));
    }

    #[tokio::test]
    async fn live_activity_updates_only_on_phase_transitions_and_counts_tools() {
        let config = Arc::new(RwLock::new(GlobalConfig::default()));
        let manager = RunManager::new().with_live_activity_config(config);
        let state = LiveActivityRunState {
            run_id: "run_1".to_string(),
            profile_slug: "default".to_string(),
            session_id: "sess_1".to_string(),
            token: "0123456789abcdef0123456789abcdef".to_string(),
            environment: ApnsEnvironment::Sandbox,
            attributes: RunActivityAttributes {
                session_id: "sess_1".to_string(),
                profile_slug: "default".to_string(),
                run_id: "run_1".to_string(),
                avatar: None,
                started_at: 1.0,
            },
            content: RunActivityContentState {
                phase: LiveActivityPhase::Thinking,
                session_title: "New chat".to_string(),
                active_tool: None,
                step_count: 0,
                completed_at: None,
                final_state: None,
            },
        };
        manager
            .live_activities
            .write()
            .await
            .insert("run_1".to_string(), state);

        // Repeated thinking/text deltas keep the same phase and step count.
        manager
            .notify_live_activity_event(
                "run_1",
                &RunEventKind::ThinkingDelta {
                    delta: "a".to_string(),
                },
            )
            .await;
        manager
            .notify_live_activity_event(
                "run_1",
                &RunEventKind::TextDelta {
                    delta: "b".to_string(),
                },
            )
            .await;
        {
            let states = manager.live_activities.read().await;
            let current = states.get("run_1").unwrap();
            assert_eq!(current.content.phase, LiveActivityPhase::Streaming);
            assert_eq!(current.content.step_count, 0);
        }

        for name in ["read_file", "write_file"] {
            manager
                .notify_live_activity_event(
                    "run_1",
                    &RunEventKind::ToolStarted {
                        tool_call_id: format!("call_{name}"),
                        name: name.to_string(),
                        arguments: serde_json::json!({}),
                    },
                )
                .await;
            let states = manager.live_activities.read().await;
            let current = states.get("run_1").unwrap();
            assert_eq!(current.content.phase, LiveActivityPhase::Tool);
            assert_eq!(current.content.active_tool.as_deref(), Some(name));
        }
        assert_eq!(
            manager
                .live_activities
                .read()
                .await
                .get("run_1")
                .unwrap()
                .content
                .step_count,
            2
        );

        // Session title updates (auto-rename or manual rename) flow into content-state.
        manager
            .notify_live_activity_event(
                "run_1",
                &RunEventKind::SessionUpdated {
                    target_session_id: "sess_1".to_string(),
                    title: Some("Fixed title".to_string()),
                    archived: None,
                    model_override: None,
                },
            )
            .await;
        assert_eq!(
            manager
                .live_activities
                .read()
                .await
                .get("run_1")
                .unwrap()
                .content
                .session_title,
            "Fixed title"
        );
        manager
            .notify_session_title_changed("default", "sess_1", "Manual title")
            .await;
        assert_eq!(
            manager
                .live_activities
                .read()
                .await
                .get("run_1")
                .unwrap()
                .content
                .session_title,
            "Manual title"
        );

        manager
            .notify_live_activity_event(
                "run_1",
                &RunEventKind::RunCompleted {
                    usage: None,
                    duration_ms: Some(10),
                },
            )
            .await;
        {
            let states = manager.live_activities.read().await;
            let current = states.get("run_1").unwrap();
            assert_eq!(current.content.phase, LiveActivityPhase::Completed);
            assert_eq!(current.content.final_state.as_deref(), Some("Completed"));
        }
        assert!(
            manager
                .finish_live_activity("run_1", "completed", None)
                .await
        );
        assert!(manager.live_activities.read().await.is_empty());
        assert!(
            !manager
                .finish_live_activity("run_1", "completed", None)
                .await
        );
    }

    #[tokio::test]
    async fn live_activity_registration_dedups_by_session() {
        let manager = RunManager::new();
        manager.active_sessions.write().await.insert(
            ("default".to_string(), "sess_1".to_string()),
            "run_1".to_string(),
        );
        assert!(
            manager
                .register_live_activity(
                    "default",
                    "sess_1",
                    "run_1",
                    "New chat",
                    None,
                    1.0,
                    "0123456789abcdef0123456789abcdef".to_string(),
                    ApnsEnvironment::Sandbox,
                )
                .await
        );

        // A new run in the same session replaces the previous run's token.
        manager.active_sessions.write().await.insert(
            ("default".to_string(), "sess_1".to_string()),
            "run_2".to_string(),
        );
        assert!(
            manager
                .register_live_activity(
                    "default",
                    "sess_1",
                    "run_2",
                    "Renamed",
                    None,
                    2.0,
                    "fedcba9876543210fedcba9876543210".to_string(),
                    ApnsEnvironment::Sandbox,
                )
                .await
        );
        let states = manager.live_activities.read().await;
        assert_eq!(states.len(), 1);
        let current = states.get("run_2").unwrap();
        assert_eq!(current.session_id, "sess_1");
        assert_eq!(current.content.session_title, "Renamed");
    }
}

#[cfg(test)]
mod steer_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tempfile::TempDir;
    use zhermex_core::traits::LlmEventStream;

    /// Provider whose first call streams one delta then hangs forever (the run
    /// loop must break out of it on steer/cancel), and whose later calls
    /// complete immediately.
    #[derive(Default)]
    struct HangThenDoneProvider {
        calls: Arc<AtomicUsize>,
    }

    impl HangThenDoneProvider {
        fn new() -> (Self, Arc<AtomicUsize>) {
            let calls = Arc::new(AtomicUsize::new(0));
            (
                Self {
                    calls: calls.clone(),
                },
                calls,
            )
        }
    }

    #[async_trait]
    impl LlmProvider for HangThenDoneProvider {
        async fn stream_chat(&self, req: ChatRequest) -> Result<LlmEventStream> {
            // The auto-title task sends a bare request without tools.
            if req.tools.is_empty() {
                return Ok(Box::pin(async_stream::stream! {
                    yield Ok(LlmEvent::TextDelta { delta: "Title".to_string() });
                    yield Ok(LlmEvent::Done { finish_reason: Some("stop".to_string()) });
                }));
            }
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            let stream: LlmEventStream = if n == 0 {
                Box::pin(async_stream::stream! {
                    yield Ok(LlmEvent::TextDelta { delta: "partial ".to_string() });
                    // Hang until the run loop drops the stream.
                    std::future::pending::<()>().await;
                })
            } else {
                Box::pin(async_stream::stream! {
                    yield Ok(LlmEvent::TextDelta { delta: "resumed".to_string() });
                    yield Ok(LlmEvent::Done { finish_reason: Some("stop".to_string()) });
                })
            };
            Ok(stream)
        }
    }

    struct TestEnv {
        _dir: TempDir,
        state: AppState,
        store: ProfileStore,
        session_id: String,
        calls: Arc<AtomicUsize>,
    }

    async fn setup() -> TestEnv {
        let dir = tempfile::tempdir().unwrap();
        let (provider, calls) = HangThenDoneProvider::new();
        let state = AppState::init(zhermex_core::profile::HomeLayout::from_root(dir.path()))
            .unwrap()
            .with_provider_override(Arc::new(provider));
        let store = state.profile_store("default").await.unwrap();
        let session = store.create_session("New chat", "chat").unwrap();
        TestEnv {
            _dir: dir,
            state,
            store,
            session_id: session.id,
            calls,
        }
    }

    async fn wait_until<Fut>(
        timeout: std::time::Duration,
        mut cond: impl FnMut() -> Fut,
    ) -> std::result::Result<(), ()>
    where
        Fut: std::future::Future<Output = bool>,
    {
        let deadline = tokio::time::Instant::now() + timeout;
        while !cond().await {
            if tokio::time::Instant::now() >= deadline {
                return Err(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        Ok(())
    }

    fn dump_run(env: &TestEnv, run_id: &str) {
        if let Some(r) = env.store.get_run(run_id).unwrap() {
            eprintln!(
                "DEBUG run status={} error={:?} turns={}",
                r.status, r.error, r.turns_count
            );
        } else {
            eprintln!("DEBUG run {run_id} missing");
        }
        for m in env.store.list_messages(&env.session_id).unwrap() {
            eprintln!(
                "DEBUG msg user={:?} text={:?}",
                m.role == MessageRole::User,
                user_text(&m)
            );
        }
        let events: Vec<_> = env
            .store
            .list_events_after(&env.session_id, 0)
            .unwrap()
            .iter()
            .map(|e| e.kind.event_type())
            .collect();
        eprintln!("DEBUG events: {events:?}");
    }

    fn user_text(msg: &MessageRecord) -> String {
        msg.parts
            .iter()
            .filter_map(|p| match p {
                ContentPart::Text { text } => Some(text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }

    #[tokio::test]
    async fn concurrent_starts_leave_no_orphan_message() {
        let env = setup().await;
        let start = |text: &'static str| {
            env.state.run_manager.start_user_message_run(
                env.state.clone(),
                "default".to_string(),
                env.session_id.clone(),
                vec![ContentPart::Text {
                    text: text.to_string(),
                }],
            )
        };

        let (first, second) = tokio::join!(start("first"), start("second"));
        assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);

        let user_messages = env
            .store
            .list_messages(&env.session_id)
            .unwrap()
            .into_iter()
            .filter(|m| m.role == MessageRole::User)
            .count();
        assert_eq!(user_messages, 1, "loser must not persist an orphan message");

        env.state
            .run_manager
            .cancel_session("default", &env.session_id)
            .await;
        wait_until(std::time::Duration::from_secs(10), || async {
            !env.state
                .run_manager
                .is_session_running("default", &env.session_id)
                .await
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn steer_with_no_active_run_conflicts() {
        let env = setup().await;
        let err = env
            .state
            .run_manager
            .steer_session(
                env.state.clone(),
                "default",
                &env.session_id,
                vec![ContentPart::Text {
                    text: "steer".to_string(),
                }],
            )
            .await
            .unwrap_err();
        assert!(matches!(err, ZhermexError::Conflict(_)));
    }

    #[tokio::test]
    async fn retry_reruns_last_user_message_without_inserting_a_new_one() {
        let env = setup().await;
        let msg = env
            .store
            .insert_message(
                &env.session_id,
                None,
                MessageRole::User,
                &[ContentPart::Text {
                    text: "hello".to_string(),
                }],
                None,
            )
            .unwrap();

        let (run, retried) = env
            .state
            .run_manager
            .retry_session(
                env.state.clone(),
                "default".to_string(),
                env.session_id.clone(),
                RunTraceContext::default(),
            )
            .await
            .unwrap();
        assert_eq!(retried.id, msg.id, "retry must reuse the last user message");
        assert_eq!(run.session_id, env.session_id);

        let user_messages = env
            .store
            .list_messages(&env.session_id)
            .unwrap()
            .into_iter()
            .filter(|m| m.role == MessageRole::User)
            .count();
        assert_eq!(
            user_messages, 1,
            "retry must not insert a duplicate message"
        );

        // Clean up the spawned run (test provider hangs on its first call).
        env.state
            .run_manager
            .cancel_session("default", &env.session_id)
            .await;
        wait_until(std::time::Duration::from_secs(10), || async {
            !env.state
                .run_manager
                .is_session_running("default", &env.session_id)
                .await
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn retry_without_user_message_is_rejected() {
        let env = setup().await;
        let err = env
            .state
            .run_manager
            .retry_session(
                env.state.clone(),
                "default".to_string(),
                env.session_id.clone(),
                RunTraceContext::default(),
            )
            .await
            .unwrap_err();
        assert!(matches!(err, ZhermexError::Validation(_)));
    }

    #[tokio::test]
    async fn steer_interrupts_stream_commits_partial_and_resumes() {
        let env = setup().await;
        let (run, _msg) = env
            .state
            .run_manager
            .start_user_message_run(
                env.state.clone(),
                "default".to_string(),
                env.session_id.clone(),
                vec![ContentPart::Text {
                    text: "hello".to_string(),
                }],
            )
            .await
            .unwrap();

        wait_until(std::time::Duration::from_secs(10), || async {
            env.calls.load(Ordering::SeqCst) == 1
        })
        .await
        .unwrap_or_else(|_| dump_run(&env, &run.id));

        let (steer_run_id, steer_msg_id) = env
            .state
            .run_manager
            .steer_session(
                env.state.clone(),
                "default",
                &env.session_id,
                vec![ContentPart::Text {
                    text: "change of plan".to_string(),
                }],
            )
            .await
            .unwrap();
        assert_eq!(steer_run_id, run.id);

        wait_until(std::time::Duration::from_secs(10), || async {
            !env.state
                .run_manager
                .is_session_running("default", &env.session_id)
                .await
        })
        .await
        .unwrap();

        assert_eq!(
            env.store.get_run(&run.id).unwrap().unwrap().status,
            "completed"
        );
        let messages = env.store.list_messages(&env.session_id).unwrap();
        let steer_msg = messages.iter().find(|m| m.id == steer_msg_id).unwrap();
        assert_eq!(steer_msg.role, MessageRole::User);
        assert_eq!(user_text(steer_msg), "change of plan");
        // Partial assistant output committed before the steer.
        assert!(
            messages
                .iter()
                .any(|m| m.role == MessageRole::Assistant && user_text(m) == "partial ")
        );
        // The run resumed and produced the post-steer response.
        assert!(
            messages
                .iter()
                .any(|m| m.role == MessageRole::Assistant && user_text(m) == "resumed")
        );
        assert!(env.calls.load(Ordering::SeqCst) >= 2);
    }

    #[tokio::test]
    async fn queued_message_drains_after_cancelled_run() {
        let env = setup().await;
        let (run, _msg) = env
            .state
            .run_manager
            .start_user_message_run(
                env.state.clone(),
                "default".to_string(),
                env.session_id.clone(),
                vec![ContentPart::Text {
                    text: "long task".to_string(),
                }],
            )
            .await
            .unwrap();

        wait_until(std::time::Duration::from_secs(10), || async {
            env.calls.load(Ordering::SeqCst) == 1
        })
        .await
        .unwrap_or_else(|_| dump_run(&env, &run.id));

        let queued = env
            .store
            .enqueue_message(
                &env.session_id,
                &[ContentPart::Text {
                    text: "next instruction".to_string(),
                }],
            )
            .unwrap();
        assert_eq!(queued.position, 0);

        // Cancelling reaches a terminal state, which drains the queue.
        assert!(
            env.state
                .run_manager
                .cancel_session("default", &env.session_id)
                .await
        );

        wait_until(std::time::Duration::from_secs(10), || async {
            !env.state
                .run_manager
                .is_session_running("default", &env.session_id)
                .await
                && env.calls.load(Ordering::SeqCst) >= 2
        })
        .await
        .unwrap();

        wait_until(std::time::Duration::from_secs(10), || async {
            env.store
                .list_queued_messages(&env.session_id)
                .unwrap()
                .is_empty()
        })
        .await
        .unwrap();

        assert!(
            env.store
                .list_messages(&env.session_id)
                .unwrap()
                .iter()
                .any(|m| m.role == MessageRole::User && user_text(m) == "next instruction")
        );
        // The drained run completed on its own.
        let active = env
            .store
            .get_active_run_for_session(&env.session_id)
            .unwrap();
        assert!(active.is_none());
        let _ = run;
    }

    struct CaptureProvider {
        captured: Arc<std::sync::Mutex<Vec<Vec<ChatMessage>>>>,
    }

    #[async_trait]
    impl LlmProvider for CaptureProvider {
        async fn stream_chat(&self, request: ChatRequest) -> Result<LlmEventStream> {
            self.captured.lock().unwrap().push(request.messages);
            let stream: LlmEventStream = Box::pin(async_stream::stream! {
                yield Ok(LlmEvent::TextDelta { delta: "ok".to_string() });
                yield Ok(LlmEvent::Done { finish_reason: Some("stop".to_string()) });
            });
            Ok(stream)
        }
    }

    #[tokio::test]
    async fn slash_and_explicit_skills_preload_in_dynamic_context_only() {
        let dir = tempfile::tempdir().unwrap();
        let captured = Arc::new(std::sync::Mutex::new(Vec::new()));
        let state = AppState::init(zhermex_core::profile::HomeLayout::from_root(dir.path()))
            .unwrap()
            .with_provider_override(Arc::new(CaptureProvider {
                captured: captured.clone(),
            }));
        let store = state.profile_store("default").await.unwrap();
        let layout = state.home.profile("default").unwrap();

        let skill_dir = layout.skills_dir().join("devops").join("dockstack-api");
        std::fs::create_dir_all(&skill_dir).unwrap();
        std::fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: dockstack-api\ndescription: Manage Docker stacks\n---\n# Dockstack Procedure\nRun healthcheck first.",
        )
        .unwrap();

        let run_and_wait = |session_id: String, text: &str, skills: Vec<String>| {
            let state = state.clone();
            let text = text.to_string();
            async move {
                let (_run, msg) = state
                    .run_manager
                    .start_user_message_run_traced_with_skills(
                        state.clone(),
                        "default".to_string(),
                        session_id.clone(),
                        vec![ContentPart::Text { text }],
                        skills,
                        RunTraceContext::default(),
                    )
                    .await
                    .unwrap();
                wait_until(std::time::Duration::from_secs(10), || {
                    let state = state.clone();
                    let sid = session_id.clone();
                    async move { !state.run_manager.is_session_running("default", &sid).await }
                })
                .await
                .unwrap();
                msg
            }
        };

        let first_text = |m: &ChatMessage| match &m.parts[0] {
            ContentPart::Text { text } => text.clone(),
            other => panic!("unexpected part: {other:?}"),
        };

        // 1. Baseline: unknown `/etc/hosts` does not alter message or preload anything.
        let s1 = store.create_session("Baseline", "chat").unwrap();
        let m1 = run_and_wait(s1.id.clone(), "/etc/hosts /unknown check", Vec::new()).await;
        assert_eq!(user_text(&m1), "/etc/hosts /unknown check");

        // 2. Slash short name: `/dockstack-api répare la stack` preloads full SKILL.md.
        let s2 = store.create_session("Slash", "chat").unwrap();
        let m2 = run_and_wait(s2.id.clone(), "/dockstack-api répare la stack", Vec::new()).await;
        assert_eq!(user_text(&m2), "/dockstack-api répare la stack");

        // 3. Explicit `skills` field: preloads without any `/slug` in message text.
        let s3 = store.create_session("Explicit", "chat").unwrap();
        let _m3 = run_and_wait(
            s3.id.clone(),
            "répare la stack",
            vec!["devops/dockstack-api".to_string()],
        )
        .await;

        let reqs = captured.lock().unwrap();
        // Filter out any auto-title calls (which don't have two system messages).
        let chat_reqs: Vec<&Vec<ChatMessage>> = reqs
            .iter()
            .filter(|msgs| {
                msgs.len() >= 3
                    && msgs[0].role == MessageRole::System
                    && msgs[1].role == MessageRole::System
            })
            .collect();
        assert_eq!(chat_reqs.len(), 3);

        let baseline_static = first_text(&chat_reqs[0][0]);
        let baseline_dynamic = first_text(&chat_reqs[0][1]);
        assert!(!baseline_dynamic.contains("<preloaded_skills>"));

        let slash_static = first_text(&chat_reqs[1][0]);
        let slash_dynamic = first_text(&chat_reqs[1][1]);
        assert_eq!(
            baseline_static, slash_static,
            "static system prefix must remain byte-identical"
        );
        assert!(slash_dynamic.contains("<preloaded_skills>"));
        assert!(slash_dynamic.contains("slug=\"devops/dockstack-api\""));
        assert!(slash_dynamic.contains("# Dockstack Procedure\nRun healthcheck first."));

        let explicit_static = first_text(&chat_reqs[2][0]);
        let explicit_dynamic = first_text(&chat_reqs[2][1]);
        assert_eq!(baseline_static, explicit_static);
        assert!(explicit_dynamic.contains("<preloaded_skills>"));
        assert!(explicit_dynamic.contains("# Dockstack Procedure\nRun healthcheck first."));
    }
}
