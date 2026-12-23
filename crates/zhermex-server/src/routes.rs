use std::collections::{BTreeMap, HashMap, HashSet};
use std::convert::Infallible;
use std::path::Path as FsPath;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use axum::extract::{DefaultBodyLimit, Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Sse;
use axum::response::sse::{Event, KeepAlive};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use axum_extra::extract::CookieJar;
use chrono::{Duration as ChronoDuration, Utc};
use futures::Stream;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use utoipa::{OpenApi, ToSchema};
use zhermex_core::ZhermexError;
use zhermex_core::code::{
    CodeCycleReport, CodeIssueStatus, CodeLaunchOutcome, CodeTestResult, CodeThreadLaunch,
    CodeThreadLaunchOutcome, CodeTier, EvaluatedIssue, TierPreference, TrackerConnectionStatus,
    WorkerConnectionStatus, WorkerSkillInfo,
};
use zhermex_core::config::{
    ApnsConfig, CodeModelsConfig, CodeRepoConfig, GitHubIntegrationConfig, GlobalConfig,
    IntegrationsConfig, LogFormat, ModelPricing, NotifierKind, NotifierLinkMode,
    ObservabilityConfig, OtlpConfig, OtlpProtocol, ProfileCodeConfig, ProfileConfig,
    RetentionConfig, SecretsProviderKind, SecretsToolConfig, StorageConfig,
    T3CodeIntegrationConfig, UploadsConfig, diff_json_keys, is_code_enabled, normalize_public_url,
};
use zhermex_core::events::{RunEventKind, SessionEvent};
use zhermex_core::secrets::{
    PendingSecretRequest, SecretMetadata, SecretResolutionStatus, filter_secrets_by_query,
    validate_secret_name,
};
use zhermex_core::traits::{
    ContentPart, MemoryStore, MemoryTarget, MessageRole, Notification, ProviderModelInfo,
    TokenUsage,
};
use zhermex_storage::{
    ApnsDeviceRecord, ApnsEnvironment, AuthTokenRecord, ContentRevisionMeta, CreateCronInput,
    CronKind, CronNotifyPolicy, CronPayload, CronRecord, CronRunRecord, DailyUsagePoint,
    McpServerUsageStat, MessageRecord, ModelUsageStat, ProfileAvatar, ProfileRecord,
    QueuedMessageRecord, RunRecord, SessionCompactionRecord, SessionRecord, SourceBucket,
    SourceSplitStats, ToolUsageStat, UpdateCronInput, UsageTotals, UserRecord, UserRole,
};
use zhermex_tools::apns::normalize_live_activity_token;
use zhermex_tools::config::redact_global_config;
use zhermex_tools::mcp::{McpServerStatus, McpToolInfo};
use zhermex_tools::memory::MarkdownMemoryStore;
use zhermex_tools::notify::{NotifyTarget, notifier_kind_str, send_notification_checked};
use zhermex_tools::secrets::{
    build_secret_provider, resolve_notifier_config_secrets, resolve_profile_config_secrets,
    resolve_provider_config_secrets,
};
use zhermex_tools::skills::{
    SkillDetail, SkillInfo, delete_skill as remove_skill_dir, list_skills as discover_skill_infos,
    read_skill_detail, resolve_preloaded_skills, skill_exists, write_skill_content,
};
use zhermex_tools::versioning::{
    RevisionOrigin, capture_memory_baseline, record_memory_baseline, record_memory_revision,
};

use crate::attachments::{
    AttachmentUploadResponse, delete_attachment, get_attachment, upload_attachment,
    validate_and_normalize_parts,
};
use crate::auth::{
    AuthContext, PROFILE_HEADER_NAME, SESSION_COOKIE_NAME, build_session_cookie,
    clear_session_cookie,
};
use crate::error::{ApiError, ErrorBody};
use crate::runs::{
    RunTraceContext, compact_session_now_traced, drain_session_queue_now_traced, emit_event,
};
use crate::state::AppState;
use crate::telemetry::RequestId;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Zhermex API",
        version = "0.1.0",
        description = "Lightweight autonomous personal AI agent API"
    ),
    paths(
        health,
        health_details,
        get_usage_stats,
        auth_status,
        auth_setup,
        auth_login,
        auth_logout,
        auth_me,
        list_tokens,
        create_token,
        revoke_token,
        list_profiles,
        create_profile,
        update_profile,
        list_sessions,
        create_session,
        get_session,
        update_session,
        delete_session,
        send_message,
        steer_session,
        retry_session,
        get_session_queue,
        update_session_queue,
        delete_session_queue,
        drain_session_queue,
        compact_session,
        stream_session,
        cancel_run,
        register_run_live_activity,
        submit_run_secret,
        list_secrets,
        put_secret,
        delete_secret,
        search_sessions,
        get_memory,
        put_memory,
        list_skills,
        get_skill,
        put_skill,
        delete_skill,
        crate::revisions::list_revisions,
        crate::revisions::list_revision_targets,
        crate::revisions::get_revision,
        crate::revisions::diff_revision,
        crate::revisions::restore_revision,
        get_config,
        put_config,
        list_provider_models,
        test_notify,
        list_apns_devices,
        register_apns_device,
        delete_apns_device,
        list_mcp_servers,
        reload_mcp_servers,
        list_crons,
        create_cron,
        get_cron,
        update_cron,
        delete_cron,
        run_cron_now,
        crate::code::list_code_issues,
        crate::code::launch_code_issue,
        crate::code::launch_code_thread,
        crate::code::list_code_threads,
        crate::code::list_code_skills,
        crate::code::run_code_cycle,
        crate::code::test_code_connections,
        crate::attachments::upload_attachment,
        crate::attachments::get_attachment,
        crate::attachments::delete_attachment,
    ),
    components(schemas(
        ErrorBody,
        HealthResponse,
        HealthDetailsResponse,
        ActiveRunsHealth,
        McpHealthSummary,
        McpServerHealthItem,
        StorageHealthSummary,
        CronsHealthSummary,
        ScheduledCronItem,
        ObservabilityHealthSummary,
        UsageStatsResponse,
        UsageTotals,
        SourceBucket,
        SourceSplitStats,
        DailyUsagePoint,
        ModelUsageStat,
        ToolUsageStat,
        McpServerUsageStat,
        LogFormat,
        NotifierKind,
        NotifierLinkMode,
        ApnsConfig,
        ApnsEnvironment,
        ApnsDeviceRecord,
        ApnsDevicesResponse,
        RegisterApnsDeviceRequest,
        ObservabilityConfig,
        OtlpConfig,
        OtlpProtocol,
        ModelPricing,
        AuthStatusResponse,
        SetupRequest,
        LoginRequest,
        AuthSuccessResponse,
        MeResponse,
        CreateTokenRequest,
        CreatedTokenResponse,
        CreateProfileRequest,
        CreateSessionRequest,
        UpdateSessionRequest,
        SessionListItem,
        crate::runs::RunActivity,
        crate::runs::SessionActivity,
        SessionDetailResponse,
        SessionSearchResult,
        SendMessageRequest,
        SendMessageResponse,
        SteerRequest,
        SteerResponse,
        QueueReorderRequest,
        QueueDrainResponse,
        QueuedMessageRecord,
        CompactSessionResponse,
        CancelRunResponse,
        RegisterLiveActivityRequest,
        LiveActivityRegistrationResponse,
        SubmitRunSecretRequest,
        SubmitRunSecretResponse,
        PendingSecretRequest,
        SecretResolutionStatus,
        SecretMetadata,
        SecretsProviderKind,
        SecretsToolConfig,
        SecretsListResponse,
        PutSecretRequest,
        DeleteSecretResponse,
        MemoryResponse,
        PutMemoryRequest,
        PutSkillRequest,
        ContentRevisionMeta,
        crate::revisions::RevisionFileView,
        crate::revisions::RevisionDetailResponse,
        crate::revisions::RevisionDiffFile,
        crate::revisions::RevisionDiffResponse,
        ConfigResponse,
        PutConfigRequest,
        ProviderModelsResponse,
        ProviderModelInfo,
        TestNotifyRequest,
        TestNotifyResponse,
        McpServerStatus,
        McpToolInfo,
        CronKind,
        CronNotifyPolicy,
        CronPayload,
        CronRecord,
        CronRunRecord,
        CreateCronRequest,
        UpdateCronRequest,
        CronDetailResponse,
        TriggerCronResponse,
        UserRecord,
        UserRole,
        ProfileRecord,
        AuthTokenRecord,
        SessionRecord,
        SessionCompactionRecord,
        MessageRecord,
        RunRecord,
        SessionEvent,
        RunEventKind,
        MessageRole,
        ContentPart,
        TokenUsage,
        MemoryTarget,
        SkillInfo,
        SkillDetail,
        GlobalConfig,
        IntegrationsConfig,
        T3CodeIntegrationConfig,
        GitHubIntegrationConfig,
        ProfileConfig,
        ProfileCodeConfig,
        CodeRepoConfig,
        CodeModelsConfig,
        CodeTier,
        TierPreference,
        CodeIssueStatus,
        EvaluatedIssue,
        CodeLaunchOutcome,
        CodeThreadLaunchOutcome,
        CodeThreadLaunch,
        WorkerSkillInfo,
        CodeCycleReport,
        TrackerConnectionStatus,
        WorkerConnectionStatus,
        CodeTestResult,
        crate::code::CodeIssuesResponse,
        crate::code::CodeLaunchRequest,
        crate::code::CodeThreadLaunchRequest,
        crate::code::CodeRunRequest,
        crate::code::CodeTestRequest,
        UploadsConfig,
        StorageConfig,
        RetentionConfig,
        AttachmentUploadResponse,
    ))
)]
pub struct ApiDoc;

pub fn api_router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/health/details", get(health_details))
        .route("/stats", get(get_usage_stats))
        .route("/usage", get(get_usage_stats))
        .route("/openapi.json", get(openapi_json))
        .route("/auth/status", get(auth_status))
        .route("/auth/setup", post(auth_setup))
        .route("/auth/login", post(auth_login))
        .route("/auth/logout", post(auth_logout))
        .route("/auth/me", get(auth_me))
        .route("/auth/tokens", get(list_tokens).post(create_token))
        .route("/auth/tokens/{id}", delete(revoke_token))
        .route("/profiles", get(list_profiles).post(create_profile))
        .route("/profiles/{slug}", patch(update_profile))
        .route("/sessions", get(list_sessions).post(create_session))
        .route("/sessions/search", get(search_sessions))
        .route(
            "/sessions/{id}",
            get(get_session)
                .patch(update_session)
                .delete(delete_session),
        )
        .route("/sessions/{id}/messages", post(send_message))
        .route("/sessions/{id}/steer", post(steer_session))
        .route("/sessions/{id}/retry", post(retry_session))
        .route(
            "/sessions/{id}/queue",
            get(get_session_queue).post(drain_session_queue),
        )
        .route(
            "/sessions/{id}/queue/{message_id}",
            axum::routing::patch(update_session_queue).delete(delete_session_queue),
        )
        .route("/sessions/{id}/compact", post(compact_session))
        .route("/sessions/{id}/stream", get(stream_session))
        .route("/events", get(stream_activities))
        .route("/runs/{id}/cancel", post(cancel_run))
        .route("/runs/{id}/live-activity", post(register_run_live_activity))
        .route("/runs/{id}/secrets/{request_id}", post(submit_run_secret))
        .route("/secrets", get(list_secrets))
        .route(
            "/secrets/{name}",
            axum::routing::put(put_secret).delete(delete_secret),
        )
        .route("/memory/{target}", get(get_memory).put(put_memory))
        .route("/revisions", get(crate::revisions::list_revisions))
        .route(
            "/revision-targets",
            get(crate::revisions::list_revision_targets),
        )
        .route("/revisions/{id}", get(crate::revisions::get_revision))
        .route("/revisions/{id}/diff", get(crate::revisions::diff_revision))
        .route(
            "/revisions/{id}/restore",
            post(crate::revisions::restore_revision),
        )
        .route("/skills", get(list_skills))
        .route(
            "/skills/{*name}",
            get(get_skill).put(put_skill).delete(delete_skill),
        )
        .route("/config", get(get_config).put(put_config))
        .route("/providers/{name}/models", get(list_provider_models))
        .route("/notify/test", post(test_notify))
        .route(
            "/devices/apns",
            get(list_apns_devices).post(register_apns_device),
        )
        .route("/devices/apns/{token}", delete(delete_apns_device))
        .route("/mcp", get(list_mcp_servers))
        .route("/mcp/reload", post(reload_mcp_servers))
        .route("/crons", get(list_crons).post(create_cron))
        .route(
            "/crons/{id}",
            get(get_cron).patch(update_cron).delete(delete_cron),
        )
        .route("/crons/{id}/run", post(run_cron_now))
        .route("/code/issues", get(crate::code::list_code_issues))
        .route("/code/launch", post(crate::code::launch_code_issue))
        .route(
            "/code/threads",
            get(crate::code::list_code_threads).post(crate::code::launch_code_thread),
        )
        .route("/code/skills", get(crate::code::list_code_skills))
        .route("/code/run", post(crate::code::run_code_cycle))
        .route("/code/test", post(crate::code::test_code_connections))
        // Only the upload route drops axum's fixed 2 MiB body limit; it
        // enforces `uploads.max_file_bytes` itself while streaming chunks.
        .route(
            "/attachments",
            post(upload_attachment).layer(DefaultBodyLimit::disable()),
        )
        .route(
            "/attachments/{id}",
            get(get_attachment).delete(delete_attachment),
        )
}

/// Serialized OpenAPI spec, built once on first request (utoipa's builder is
/// non-trivially expensive).
static OPENAPI_SPEC: std::sync::OnceLock<String> = std::sync::OnceLock::new();

async fn openapi_json() -> impl axum::response::IntoResponse {
    let json: &'static str = OPENAPI_SPEC.get_or_init(|| {
        ApiDoc::openapi()
            .to_pretty_json()
            .unwrap_or_else(|_| "{}".to_string())
    });
    (
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        json,
    )
}

/// Extracts the telemetry request id on unauthenticated routes (no AuthContext).
fn request_id_from_ext(req_id: Option<Extension<RequestId>>) -> String {
    req_id.map(|Extension(id)| id.0).unwrap_or_default()
}

pub(crate) fn request_id_of(auth: &AuthContext) -> &str {
    auth.request_id.as_deref().unwrap_or("")
}

fn trace_from_auth(auth: &AuthContext) -> RunTraceContext {
    RunTraceContext {
        request_id: auth.request_id.clone(),
        user_id: Some(auth.user.id.clone()),
    }
}

/// Emits `stream.disconnected` exactly once when the SSE stream is dropped
/// (client disconnect, error or completion), together with the event counters
/// accumulated while the stream was alive.
struct StreamDisconnectGuard {
    stream_kind: &'static str,
    request_id: String,
    session_id: String,
    profile: String,
    user_id: String,
    after_seq: i64,
    started: Instant,
    replayed_events: Arc<AtomicU64>,
    live_events: Arc<AtomicU64>,
    lagged_events: Arc<AtomicU64>,
}

impl StreamDisconnectGuard {
    fn new(
        stream_kind: &'static str,
        request_id: String,
        session_id: String,
        profile: String,
        user_id: String,
        after_seq: i64,
    ) -> Self {
        Self {
            stream_kind,
            request_id,
            session_id,
            profile,
            user_id,
            after_seq,
            started: Instant::now(),
            replayed_events: Arc::new(AtomicU64::new(0)),
            live_events: Arc::new(AtomicU64::new(0)),
            lagged_events: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl Drop for StreamDisconnectGuard {
    fn drop(&mut self) {
        tracing::info!(
            event = "stream.disconnected",
            stream_kind = self.stream_kind,
            request_id = %self.request_id,
            session_id = %self.session_id,
            profile = %self.profile,
            user_id = %self.user_id,
            after_seq = self.after_seq,
            replayed_events = self.replayed_events.load(Ordering::Relaxed),
            live_events = self.live_events.load(Ordering::Relaxed),
            lagged_events = self.lagged_events.load(Ordering::Relaxed),
            duration_ms = self.started.elapsed().as_millis() as u64,
            "stream.disconnected"
        );
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/health",
    responses((status = 200, body = HealthResponse))
)]
async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthStatusResponse {
    pub needs_setup: bool,
    pub authenticated: bool,
    pub user: Option<UserRecord>,
    pub active_profile: Option<ProfileRecord>,
    pub code_enabled: bool,
    pub code_enabled_by_profile: BTreeMap<String, bool>,
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/status",
    responses((status = 200, body = AuthStatusResponse))
)]
async fn auth_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<Json<AuthStatusResponse>, ApiError> {
    let needs_setup = state.global_store.user_count()? == 0;
    if needs_setup {
        return Ok(Json(AuthStatusResponse {
            needs_setup: true,
            authenticated: false,
            user: None,
            active_profile: None,
            code_enabled: false,
            code_enabled_by_profile: BTreeMap::new(),
        }));
    }

    let raw_token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            jar.get(SESSION_COOKIE_NAME)
                .map(|c| c.value().to_string())
                .filter(|v| !v.is_empty())
        });

    if let Some(token) = raw_token
        && let Some((user, _session)) = state.global_store.validate_auth_session(&token)?
    {
        let requested_profile = headers
            .get(PROFILE_HEADER_NAME)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty());

        let active_profile = if let Some(req_slug) = requested_profile {
            state
                .global_store
                .get_profile_for_user(&user.id, req_slug)?
                .or(state
                    .global_store
                    .get_profile_for_user(&user.id, &user.default_profile_id)?)
        } else {
            state
                .global_store
                .get_profile_for_user(&user.id, &user.default_profile_id)?
        };
        let profiles = state.global_store.list_profiles_for_user(&user.id)?;
        let code_enabled_by_profile = crate::code::code_enabled_by_profile(&state, &profiles).await;
        let code_enabled = active_profile
            .as_ref()
            .and_then(|profile| code_enabled_by_profile.get(&profile.slug).copied())
            .unwrap_or(false);
        return Ok(Json(AuthStatusResponse {
            needs_setup: false,
            authenticated: true,
            user: Some(user),
            active_profile,
            code_enabled,
            code_enabled_by_profile,
        }));
    }

    Ok(Json(AuthStatusResponse {
        needs_setup: false,
        authenticated: false,
        user: None,
        active_profile: None,
        code_enabled: false,
        code_enabled_by_profile: BTreeMap::new(),
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetupRequest {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub profile_slug: Option<String>,
    #[serde(default)]
    pub profile_name: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthSuccessResponse {
    pub token: String,
    pub user: UserRecord,
    pub active_profile: ProfileRecord,
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/setup",
    request_body = SetupRequest,
    responses(
        (status = 201, body = AuthSuccessResponse),
        (status = 409, body = ErrorBody)
    )
)]
async fn auth_setup(
    State(state): State<AppState>,
    req_id: Option<Extension<RequestId>>,
    jar: CookieJar,
    Json(req): Json<SetupRequest>,
) -> Result<(StatusCode, CookieJar, Json<AuthSuccessResponse>), ApiError> {
    let req_id = request_id_from_ext(req_id);
    if state.global_store.user_count()? > 0 {
        return Err(ApiError(ZhermexError::Conflict(
            "initial setup has already been completed".to_string(),
        )));
    }

    let slug = req
        .profile_slug
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("default");
    let display_name = req
        .profile_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Default");

    // Argon2id is deliberately CPU-heavy: run it on the blocking pool so it
    // never stalls Tokio worker threads.
    let global = state.global_store.clone();
    let username = req.username.clone();
    let password = req.password.clone();
    let slug = slug.to_string();
    let display_name = display_name.to_string();
    let (user, profile) = tokio::task::spawn_blocking(move || {
        global.create_user_with_default_profile(
            &username,
            &password,
            UserRole::Admin,
            &slug,
            &display_name,
        )
    })
    .await
    .map_err(|e| {
        ApiError(ZhermexError::Storage(format!(
            "auth setup task failed: {e}"
        )))
    })??;

    state.profile_store(&profile.slug).await?;

    let (cookie_secure, ttl_days) = {
        let cfg = state.config.read().await;
        (cfg.server.cookie_secure, cfg.server.session_ttl_days)
    };
    let (session, raw_token) =
        state
            .global_store
            .create_auth_session(&user.id, "web-setup", Some(ttl_days))?;

    let jar = jar.add(build_session_cookie(
        raw_token.clone(),
        cookie_secure,
        ttl_days,
    ));

    tracing::info!(event = "auth.login", request_id = %req_id, user_id = %user.id, profile = %profile.slug, token_id = %session.id, method = "setup", "auth.login");

    Ok((
        StatusCode::CREATED,
        jar,
        Json(AuthSuccessResponse {
            token: raw_token,
            user,
            active_profile: profile,
        }),
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub label: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/login",
    request_body = LoginRequest,
    responses(
        (status = 200, body = AuthSuccessResponse),
        (status = 401, body = ErrorBody)
    )
)]
async fn auth_login(
    State(state): State<AppState>,
    req_id: Option<Extension<RequestId>>,
    jar: CookieJar,
    Json(req): Json<LoginRequest>,
) -> Result<(CookieJar, Json<AuthSuccessResponse>), ApiError> {
    let req_id = request_id_from_ext(req_id);
    let username = req.username.trim();
    if username.is_empty() || req.password.is_empty() {
        tracing::warn!(event = "auth.login_failed", request_id = %req_id, user_id = "", reason = "empty_credentials", "auth.login_failed");
        return Err(ApiError(ZhermexError::Unauthorized(
            "username and password are required".to_string(),
        )));
    }
    // Argon2id verification off the async worker threads.
    let global = state.global_store.clone();
    let login_username = username.to_string();
    let login_password = req.password.clone();
    let mut auth =
        tokio::task::spawn_blocking(move || global.authenticate(&login_username, &login_password))
            .await
            .map_err(|e| {
                ApiError(ZhermexError::Storage(format!(
                    "auth login task failed: {e}"
                )))
            })?;
    let mut method = "password";
    // Local dev fallback: the simulator uses admin/password, but only when the
    // explicit ZHERMEX_DEV_LOGIN=1 opt-in is set on a debug build.
    #[cfg(debug_assertions)]
    if crate::dev_login_enabled()
        && auth.is_err()
        && username == "admin"
        && req.password == "password"
    {
        method = "dev_fallback";
        auth = match state.global_store.get_user_by_username("admin")? {
            Some(user) => Ok(user),
            None => auth,
        };
    }
    let user = match auth {
        Ok(user) => user,
        Err(err) => {
            tracing::warn!(event = "auth.login_failed", request_id = %req_id, user_id = "", reason = "invalid_credentials", "auth.login_failed");
            return Err(ApiError(err));
        }
    };

    let active_profile = state
        .global_store
        .get_profile_for_user(&user.id, &user.default_profile_id)?
        .ok_or_else(|| {
            ApiError(ZhermexError::NotFound(
                "default profile missing".to_string(),
            ))
        })?;

    state.profile_store(&active_profile.slug).await?;

    let (cookie_secure, ttl_days) = {
        let cfg = state.config.read().await;
        (cfg.server.cookie_secure, cfg.server.session_ttl_days)
    };
    let label = req.label.as_deref().unwrap_or("web");
    let (session, raw_token) =
        state
            .global_store
            .create_auth_session(&user.id, label, Some(ttl_days))?;

    let jar = jar.add(build_session_cookie(
        raw_token.clone(),
        cookie_secure,
        ttl_days,
    ));

    tracing::info!(event = "auth.login", request_id = %req_id, user_id = %user.id, profile = %active_profile.slug, token_id = %session.id, method = %method, "auth.login");

    Ok((
        jar,
        Json(AuthSuccessResponse {
            token: raw_token,
            user,
            active_profile,
        }),
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/logout",
    responses((status = 204))
)]
async fn auth_logout(
    State(state): State<AppState>,
    auth: AuthContext,
    jar: CookieJar,
) -> Result<(StatusCode, CookieJar), ApiError> {
    let req_id = request_id_of(&auth);
    state
        .global_store
        .revoke_auth_session_by_token(&auth.raw_token)?;
    tracing::info!(event = "auth.logout", request_id = %req_id, user_id = %auth.user.id, profile = %auth.active_profile.slug, token_id = %auth.session.id, "auth.logout");
    let cookie_secure = state.config.read().await.server.cookie_secure;
    Ok((
        StatusCode::NO_CONTENT,
        jar.add(clear_session_cookie(cookie_secure)),
    ))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MeResponse {
    pub user: UserRecord,
    pub active_profile: ProfileRecord,
    pub profiles: Vec<ProfileRecord>,
    pub code_enabled: bool,
    pub code_enabled_by_profile: BTreeMap<String, bool>,
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/me",
    responses((status = 200, body = MeResponse))
)]
async fn auth_me(
    State(state): State<AppState>,
    auth: AuthContext,
) -> Result<Json<MeResponse>, ApiError> {
    let profiles = state.global_store.list_profiles_for_user(&auth.user.id)?;
    let code_enabled_by_profile = crate::code::code_enabled_by_profile(&state, &profiles).await;
    let code_enabled = code_enabled_by_profile
        .get(&auth.active_profile.slug)
        .copied()
        .unwrap_or(false);
    Ok(Json(MeResponse {
        user: auth.user,
        active_profile: auth.active_profile,
        profiles,
        code_enabled,
        code_enabled_by_profile,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/tokens",
    responses((status = 200, body = Vec<AuthTokenRecord>))
)]
async fn list_tokens(
    State(state): State<AppState>,
    auth: AuthContext,
) -> Result<Json<Vec<AuthTokenRecord>>, ApiError> {
    let tokens = state.global_store.list_auth_sessions(&auth.user.id)?;
    Ok(Json(tokens))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateTokenRequest {
    pub label: String,
    #[serde(default)]
    pub ttl_days: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreatedTokenResponse {
    pub record: AuthTokenRecord,
    pub token: String,
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/tokens",
    request_body = CreateTokenRequest,
    responses((status = 201, body = CreatedTokenResponse))
)]
async fn create_token(
    State(state): State<AppState>,
    auth: AuthContext,
    Json(req): Json<CreateTokenRequest>,
) -> Result<(StatusCode, Json<CreatedTokenResponse>), ApiError> {
    let req_id = request_id_of(&auth);
    let label = req.label.trim();
    if label.is_empty() {
        return Err(ApiError(ZhermexError::Validation(
            "token label is required".to_string(),
        )));
    }

    let (record, token) = state.global_store.create_auth_session(
        &auth.user.id,
        label,
        req.ttl_days.map(|d| d.clamp(1, 3650)),
    )?;

    tracing::info!(event = "auth.token_created", request_id = %req_id, user_id = %auth.user.id, profile = %auth.active_profile.slug, token_id = %record.id, ttl_days = ?req.ttl_days, "auth.token_created");

    Ok((
        StatusCode::CREATED,
        Json(CreatedTokenResponse { record, token }),
    ))
}

#[utoipa::path(
    delete,
    path = "/api/v1/auth/tokens/{id}",
    params(("id" = String, Path, description = "Token ID")),
    responses((status = 204), (status = 404, body = ErrorBody))
)]
async fn revoke_token(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let req_id = request_id_of(&auth);
    let revoked = state
        .global_store
        .revoke_auth_session_by_id(&auth.user.id, &id)?;
    if !revoked {
        return Err(ApiError(ZhermexError::NotFound(
            "token not found".to_string(),
        )));
    }
    tracing::info!(event = "auth.token_revoked", request_id = %req_id, user_id = %auth.user.id, profile = %auth.active_profile.slug, token_id = %id, "auth.token_revoked");
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/api/v1/profiles",
    responses((status = 200, body = Vec<ProfileRecord>))
)]
async fn list_profiles(
    State(state): State<AppState>,
    auth: AuthContext,
) -> Result<Json<Vec<ProfileRecord>>, ApiError> {
    let profiles = state.global_store.list_profiles_for_user(&auth.user.id)?;
    Ok(Json(profiles))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateProfileRequest {
    pub slug: String,
    pub display_name: String,
    #[serde(default)]
    pub avatar: Option<ProfileAvatar>,
}

#[utoipa::path(
    post,
    path = "/api/v1/profiles",
    request_body = CreateProfileRequest,
    responses(
        (status = 201, body = ProfileRecord),
        (status = 409, body = ErrorBody)
    )
)]
async fn create_profile(
    State(state): State<AppState>,
    auth: AuthContext,
    Json(req): Json<CreateProfileRequest>,
) -> Result<(StatusCode, Json<ProfileRecord>), ApiError> {
    let req_id = request_id_of(&auth);
    let display_name = req.display_name.trim();
    if display_name.is_empty() {
        return Err(ApiError(ZhermexError::Validation(
            "display_name is required".to_string(),
        )));
    }

    let profile = state.global_store.create_profile(
        &auth.user.id,
        req.slug.trim(),
        display_name,
        req.avatar.as_ref(),
    )?;
    state.profile_store(&profile.slug).await?;

    tracing::info!(event = "profile.created", request_id = %req_id, user_id = %auth.user.id, profile = %profile.slug, "profile.created");

    Ok((StatusCode::CREATED, Json(profile)))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateProfileRequest {
    #[serde(default)]
    pub display_name: Option<String>,
    /// Absent = unchanged, null = reset to the auto-derived avatar, object = set.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub avatar: Option<Option<ProfileAvatar>>,
}

fn deserialize_double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    // Absent field never reaches a non-default deserializer; with
    // #[serde(default)] absent = None (outer) and null = Some(None).
    Ok(Some(Option::<T>::deserialize(deserializer)?))
}

#[utoipa::path(
    patch,
    path = "/api/v1/profiles/{slug}",
    params(("slug" = String, Path, description = "Profile slug (immutable)")),
    request_body = UpdateProfileRequest,
    responses(
        (status = 200, body = ProfileRecord),
        (status = 404, body = ErrorBody)
    )
)]
async fn update_profile(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(slug): Path<String>,
    Json(req): Json<UpdateProfileRequest>,
) -> Result<Json<ProfileRecord>, ApiError> {
    let req_id = request_id_of(&auth);
    let display_name = req
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let avatar = req
        .avatar
        .as_ref()
        .map(|inner| inner.as_ref().map(|a| a as &ProfileAvatar));
    let updated = state
        .global_store
        .update_profile_for_user(&auth.user.id, &slug, display_name, avatar)
        .map_err(ApiError::from)?;
    match updated {
        Some(profile) => {
            tracing::info!(event = "profile.updated", request_id = %req_id, user_id = %auth.user.id, profile = %profile.slug, "profile.updated");
            Ok(Json(profile))
        }
        None => Err(ApiError(ZhermexError::NotFound(format!(
            "profile '{slug}' not found"
        )))),
    }
}

#[derive(Debug, Deserialize)]
pub struct ListSessionsQuery {
    pub limit: Option<i64>,
    pub include_crons: Option<bool>,
    /// List sessions of every profile of the user, each tagged with its
    /// `profile_slug`, instead of only the active profile.
    pub all_profiles: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SessionListItem {
    #[serde(flatten)]
    pub session: SessionRecord,
    pub is_running: bool,
    /// What the agent is currently doing, when the session has an active run.
    pub activity: Option<crate::runs::RunActivity>,
    /// Owning profile, when listed across profiles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_slug: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/v1/sessions",
    params(
        ("limit" = Option<i64>, Query, description = "Max sessions to return (default 20)"),
        ("include_crons" = Option<bool>, Query, description = "Include cron-triggered sessions (default true)"),
        ("all_profiles" = Option<bool>, Query, description = "List sessions of every profile, each tagged with profile_slug (default false)")
    ),
    responses((status = 200, body = Vec<SessionListItem>))
)]
async fn list_sessions(
    State(state): State<AppState>,
    auth: AuthContext,
    Query(query): Query<ListSessionsQuery>,
) -> Result<Json<Vec<SessionListItem>>, ApiError> {
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let include_crons = query.include_crons.unwrap_or(true);

    let mut items: Vec<SessionListItem> = Vec::new();
    let profiles = if query.all_profiles.unwrap_or(false) {
        state.global_store.list_profiles_for_user(&auth.user.id)?
    } else {
        vec![auth.active_profile.clone()]
    };
    for profile in profiles {
        if !profile.enabled {
            continue;
        }
        let slug = &profile.slug;
        let store = state.profile_store(slug).await?;
        let active_ids: HashSet<String> = state
            .run_manager
            .active_session_ids(slug)
            .await
            .into_iter()
            .collect();
        let activities = state.run_manager.active_session_activities(slug).await;
        for session in store.list_sessions(limit, include_crons)? {
            items.push(SessionListItem {
                profile_slug: (query.all_profiles.unwrap_or(false)).then(|| slug.clone()),
                is_running: active_ids.contains(&session.id),
                activity: activities.get(&session.id).copied(),
                session,
            });
        }
    }
    items.sort_by(|a, b| b.session.updated_at.cmp(&a.session.updated_at));
    items.truncate(limit as usize);
    Ok(Json(items))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateSessionRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub model_override: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/v1/sessions",
    request_body = CreateSessionRequest,
    responses((status = 201, body = SessionRecord))
)]
async fn create_session(
    State(state): State<AppState>,
    auth: AuthContext,
    Json(req): Json<CreateSessionRequest>,
) -> Result<(StatusCode, Json<SessionRecord>), ApiError> {
    let req_id = request_id_of(&auth);
    let title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("New chat");
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let mut session = store.create_session(title, "chat")?;
    if let Some(model) = req
        .model_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Some(updated) = store.update_session(&session.id, None, None, Some(Some(model)))?
    {
        session = updated;
    }
    tracing::info!(event = "session.created", request_id = %req_id, session_id = %session.id, profile = %auth.active_profile.slug, user_id = %auth.user.id, source = %session.source, "session.created");
    Ok((StatusCode::CREATED, Json(session)))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SessionDetailResponse {
    pub session: SessionRecord,
    /// Owning profile (the active one, or the fallback found cross-profile).
    pub profile_slug: String,
    /// Estimated tokens of the active context (summary + messages since it),
    /// the same estimate compaction thresholds compare against.
    pub estimated_context_tokens: usize,
    pub messages: Vec<MessageRecord>,
    pub active_run: Option<RunRecord>,
    /// Every run (turn) of the session, oldest first. Clients map
    /// `MessageRecord.run_id` to `RunRecord.duration_ms` to render the final
    /// per-turn duration after a reload.
    pub runs: Vec<RunRecord>,
    /// Compaction checkpoints recorded on this session, oldest first.
    pub compactions: Vec<SessionCompactionRecord>,
    pub latest_seq: i64,
    /// Active `request_secret` prompts awaiting user input for the active run.
    #[serde(default)]
    pub pending_secrets: Vec<PendingSecretRequest>,
}

/// Which of the user's profiles owns a session (sessions live in one state.db
/// per profile; used as a fallback for cross-profile access).
async fn find_session_profile(
    state: &AppState,
    user_id: &str,
    session_id: &str,
) -> Result<Option<ProfileRecord>, ZhermexError> {
    for profile in state.global_store.list_profiles_for_user(user_id)? {
        let store = state.profile_store(&profile.slug).await?;
        if store.get_session(session_id)?.is_some() {
            return Ok(Some(profile));
        }
    }
    Ok(None)
}

#[utoipa::path(
    get,
    path = "/api/v1/sessions/{id}",
    params(("id" = String, Path, description = "Session ID")),
    responses((status = 200, body = SessionDetailResponse), (status = 404, body = ErrorBody))
)]
async fn get_session(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<Json<SessionDetailResponse>, ApiError> {
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let (store, profile_slug, session) = match store.get_session(&id)? {
        Some(session) => (store, auth.active_profile.slug.clone(), session),
        // Not in the active profile: fall back to the user's other profiles
        // (deep links to a session of another profile).
        None => match find_session_profile(&state, &auth.user.id, &id).await? {
            Some(profile) => {
                let slug = profile.slug;
                let store = state.profile_store(&slug).await?;
                let session = store.get_session(&id)?.ok_or_else(|| {
                    ApiError(ZhermexError::NotFound(format!("session '{id}' not found")))
                })?;
                (store, slug, session)
            }
            None => {
                return Err(ApiError(ZhermexError::NotFound(format!(
                    "session '{id}' not found"
                ))));
            }
        },
    };
    // Load messages ONCE and estimate context from the loaded slice.
    let layout = state.home.profile(&profile_slug)?;
    let messages = store.list_messages(&id)?;
    let compactions = store.list_session_compactions(&id)?;
    let uploads_limits = state.config.read().await.uploads;
    let estimated_context_tokens = crate::runs::estimate_session_context_tokens_from_messages(
        &state,
        &layout,
        &store,
        &session,
        &messages,
        &compactions,
        &uploads_limits,
    )?;
    let active_run = store.get_active_run_for_session(&id)?;
    let pending_secrets = match active_run.as_ref() {
        Some(run) => {
            state
                .run_manager
                .pending_secrets_for_run(&profile_slug, &run.id)
                .await
        }
        None => Vec::new(),
    };
    let runs = store.list_runs_for_session(&id)?;
    let latest_seq = store.latest_session_seq(&id)?;

    Ok(Json(SessionDetailResponse {
        session,
        profile_slug,
        estimated_context_tokens,
        messages,
        active_run,
        runs,
        compactions,
        latest_seq,
        pending_secrets,
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateSessionRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub archived: Option<bool>,
    #[serde(default)]
    pub model_override: Option<String>,
}

#[utoipa::path(
    patch,
    path = "/api/v1/sessions/{id}",
    params(("id" = String, Path, description = "Session ID")),
    request_body = UpdateSessionRequest,
    responses((status = 200, body = SessionRecord), (status = 404, body = ErrorBody))
)]
async fn update_session(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
    Json(req): Json<UpdateSessionRequest>,
) -> Result<Json<SessionRecord>, ApiError> {
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let title_ref = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let model_opt = req.model_override.as_deref().map(|m| {
        if m.trim().is_empty() {
            None
        } else {
            Some(m.trim())
        }
    });

    let updated = store
        .update_session(&id, title_ref, req.archived, model_opt)?
        .ok_or_else(|| ApiError(ZhermexError::NotFound(format!("session '{id}' not found"))))?;
    if title_ref.is_some() {
        state
            .run_manager
            .notify_session_title_changed(&auth.active_profile.slug, &id, &updated.title)
            .await;
    }
    Ok(Json(updated))
}

#[utoipa::path(
    delete,
    path = "/api/v1/sessions/{id}",
    params(("id" = String, Path, description = "Session ID")),
    responses((status = 204), (status = 404, body = ErrorBody))
)]
async fn delete_session(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let req_id = request_id_of(&auth);
    let slug = &auth.active_profile.slug;
    state.run_manager.cancel_session(slug, &id).await;
    let store = state.profile_store(slug).await?;
    let mut uploads_dir = state.home.profile(slug).ok().map(|l| l.uploads_dir());
    // Fetched before deletion: the FK sets `session_id` to NULL on delete.
    let mut storage_names = store.list_session_attachment_storage_names(&id)?;
    let mut deleted = store.delete_session(&id)?;
    // Not in the active profile: try the user's other profiles (all-sessions sidebar).
    let mut deleted_profile = slug.clone();
    if !deleted {
        for profile in state.global_store.list_profiles_for_user(&auth.user.id)? {
            if profile.slug == *slug {
                continue;
            }
            state.run_manager.cancel_session(&profile.slug, &id).await;
            let profile_store = state.profile_store(&profile.slug).await?;
            if let Ok(names) = profile_store.list_session_attachment_storage_names(&id) {
                storage_names.extend(names);
            }
            if profile_store.delete_session(&id)? {
                deleted = true;
                deleted_profile = profile.slug.clone();
                uploads_dir = state
                    .home
                    .profile(&profile.slug)
                    .ok()
                    .map(|l| l.uploads_dir());
                break;
            }
        }
    }
    if !deleted {
        return Err(ApiError(ZhermexError::NotFound(format!(
            "session '{id}' not found"
        ))));
    }
    // Best-effort removal of the session's attachment files from disk.
    if let Some(dir) = uploads_dir {
        for name in storage_names {
            if let Err(err) = tokio::fs::remove_file(dir.join(name)).await
                && err.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(error = %err, session_id = %id, "failed to remove session attachment file");
            }
        }
    }
    tracing::info!(event = "session.deleted", request_id = %req_id, session_id = %id, profile = %deleted_profile, user_id = %auth.user.id, "session.deleted");
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SendMessageRequest {
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub parts: Option<Vec<ContentPart>>,
    /// Queue the message instead of failing with 409 when a run is active.
    #[serde(default)]
    pub queue: Option<bool>,
    /// Optional list of skill slugs (or unique short names) to preload into the
    /// run's mutable system context (`<preloaded_skills>`).
    #[serde(default)]
    pub skills: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SendMessageResponse {
    pub run_id: String,
    pub message_id: String,
    /// Present when the message was queued for after the current run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<i64>,
}

#[utoipa::path(
    post,
    path = "/api/v1/sessions/{id}/messages",
    params(("id" = String, Path, description = "Session ID")),
    request_body = SendMessageRequest,
    responses(
        (status = 202, body = SendMessageResponse),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
async fn send_message(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
    Json(req): Json<SendMessageRequest>,
) -> Result<(StatusCode, Json<SendMessageResponse>), ApiError> {
    let parts = if let Some(parts) = req.parts {
        parts
    } else if let Some(text) = req.content {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(ApiError(ZhermexError::Validation(
                "message content must not be empty".to_string(),
            )));
        }
        vec![ContentPart::Text {
            text: trimmed.to_string(),
        }]
    } else {
        return Err(ApiError(ZhermexError::Validation(
            "either 'content' or 'parts' is required".to_string(),
        )));
    };

    let slug = auth.active_profile.slug.clone();

    // Attachments are validated against the live uploads limits before the
    // queue/run branch: both paths persist normalized parts.
    let store = state.profile_store(&slug).await?;
    let uploads = state.config.read().await.uploads;
    let (parts, attachment_ids) = validate_and_normalize_parts(&store, parts, &uploads)?;

    // Validate skill references upfront (both explicit `skills` and inline `/slug`
    // tokens) so ambiguous/missing/oversized skills fail before queueing or spawning.
    let layout = state.home.profile(&slug)?;
    let _ = resolve_preloaded_skills(&layout, &parts, &req.skills)?;

    // Durable queue path (#17): while a run is active, `queue: true` persists
    // the message instead of returning 409. The queue is drained automatically
    // when the run reaches a terminal state.
    if req.queue.unwrap_or(false) && state.run_manager.is_session_running(&slug, &id).await {
        if store.get_session(&id)?.is_none() {
            return Err(ApiError(ZhermexError::NotFound(format!(
                "session '{id}' not found"
            ))));
        }
        let queued = store.enqueue_message_with_skills(&id, &parts, &req.skills)?;
        if !attachment_ids.is_empty() {
            store.link_attachments_to_session(&attachment_ids, &id)?;
        }
        if let Some(run_id) = state.run_manager.active_run_id(&slug, &id).await {
            let _ = emit_event(
                &state.run_manager,
                &store,
                &slug,
                &id,
                &run_id,
                zhermex_core::events::RunEventKind::MessageQueued {
                    message_id: queued.id.clone(),
                    position: queued.position,
                },
            )
            .await;
        }
        // Size metrics only: message content is never logged.
        let parts_count = parts.len();
        let chars = parts
            .iter()
            .map(|p| match p {
                ContentPart::Text { text } => text.chars().count(),
                _ => 0,
            })
            .sum::<usize>();
        tracing::info!(event = "message.queued", request_id = request_id_of(&auth), session_id = %id, profile = %auth.active_profile.slug, user_id = %auth.user.id, queued_id = %queued.id, parts_count, chars, position = "back", "message.queued");
        return Ok((
            StatusCode::ACCEPTED,
            Json(SendMessageResponse {
                run_id: state
                    .run_manager
                    .active_run_id(&slug, &id)
                    .await
                    .unwrap_or_default(),
                message_id: queued.id,
                queued: Some(true),
                position: Some(queued.position),
            }),
        ));
    }

    let (run, msg) = state
        .run_manager
        .start_user_message_run_traced_with_skills(
            state.clone(),
            slug,
            id,
            parts,
            req.skills,
            RunTraceContext {
                request_id: auth.request_id,
                user_id: Some(auth.user.id),
            },
        )
        .await?;

    Ok((
        StatusCode::ACCEPTED,
        Json(SendMessageResponse {
            run_id: run.id,
            message_id: msg.id,
            queued: None,
            position: None,
        }),
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SteerRequest {
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub parts: Option<Vec<ContentPart>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SteerResponse {
    pub run_id: String,
    pub message_id: String,
}

#[utoipa::path(
    post,
    path = "/api/v1/sessions/{id}/steer",
    params(("id" = String, Path, description = "Session ID")),
    request_body = SteerRequest,
    responses(
        (status = 202, body = SteerResponse),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
async fn steer_session(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
    Json(req): Json<SteerRequest>,
) -> Result<(StatusCode, Json<SteerResponse>), ApiError> {
    let parts = if let Some(parts) = req.parts {
        parts
    } else if let Some(text) = req.content {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(ApiError(ZhermexError::Validation(
                "message content must not be empty".to_string(),
            )));
        }
        vec![ContentPart::Text {
            text: trimmed.to_string(),
        }]
    } else {
        return Err(ApiError(ZhermexError::Validation(
            "either 'content' or 'parts' is required".to_string(),
        )));
    };

    let slug = auth.active_profile.slug.clone();
    let store = state.profile_store(&slug).await?;
    if store.get_session(&id)?.is_none() {
        return Err(ApiError(ZhermexError::NotFound(format!(
            "session '{id}' not found"
        ))));
    }
    let uploads = state.config.read().await.uploads;
    let (parts, _attachment_ids) = validate_and_normalize_parts(&store, parts, &uploads)?;

    let (run_id, message_id) = state
        .run_manager
        .steer_session_traced(state.clone(), &slug, &id, parts, trace_from_auth(&auth))
        .await?;

    Ok((
        StatusCode::ACCEPTED,
        Json(SteerResponse { run_id, message_id }),
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/sessions/{id}/retry",
    params(("id" = String, Path, description = "Session ID")),
    responses(
        (status = 202, body = SendMessageResponse),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
/// Starts a new run on the session's last user message without inserting a
/// new one (retry after a failed run).
async fn retry_session(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<SendMessageResponse>), ApiError> {
    let slug = auth.active_profile.slug.clone();
    let (run, msg) = state
        .run_manager
        .retry_session(
            state.clone(),
            slug,
            id,
            RunTraceContext {
                request_id: auth.request_id,
                user_id: Some(auth.user.id),
            },
        )
        .await?;

    Ok((
        StatusCode::ACCEPTED,
        Json(SendMessageResponse {
            run_id: run.id,
            message_id: msg.id,
            queued: None,
            position: None,
        }),
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct QueueReorderRequest {
    /// New 0-based index in the ordered queue.
    pub position: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct QueueDrainResponse {
    pub drained: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/v1/sessions/{id}/queue",
    params(("id" = String, Path, description = "Session ID")),
    responses((status = 200, body = Vec<QueuedMessageRecord>), (status = 404, body = ErrorBody))
)]
async fn get_session_queue(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<Json<Vec<QueuedMessageRecord>>, ApiError> {
    let store = state.profile_store(&auth.active_profile.slug).await?;
    if store.get_session(&id)?.is_none() {
        return Err(ApiError(ZhermexError::NotFound(format!(
            "session '{id}' not found"
        ))));
    }
    Ok(Json(store.list_queued_messages(&id)?))
}

#[utoipa::path(
    patch,
    path = "/api/v1/sessions/{id}/queue/{message_id}",
    params(
        ("id" = String, Path, description = "Session ID"),
        ("message_id" = String, Path, description = "Queued message ID")
    ),
    request_body = QueueReorderRequest,
    responses((status = 200, body = Vec<QueuedMessageRecord>), (status = 404, body = ErrorBody))
)]
async fn update_session_queue(
    State(state): State<AppState>,
    auth: AuthContext,
    Path((id, message_id)): Path<(String, String)>,
    Json(req): Json<QueueReorderRequest>,
) -> Result<Json<Vec<QueuedMessageRecord>>, ApiError> {
    let store = state.profile_store(&auth.active_profile.slug).await?;
    if !store.reorder_queued_message(&id, &message_id, req.position)? {
        return Err(ApiError(ZhermexError::NotFound(format!(
            "queued message '{message_id}' not found"
        ))));
    }
    Ok(Json(store.list_queued_messages(&id)?))
}

#[utoipa::path(
    delete,
    path = "/api/v1/sessions/{id}/queue/{message_id}",
    params(
        ("id" = String, Path, description = "Session ID"),
        ("message_id" = String, Path, description = "Queued message ID")
    ),
    responses((status = 204), (status = 404, body = ErrorBody))
)]
async fn delete_session_queue(
    State(state): State<AppState>,
    auth: AuthContext,
    Path((id, message_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let store = state.profile_store(&auth.active_profile.slug).await?;
    if !store.delete_queued_message(&id, &message_id)? {
        return Err(ApiError(ZhermexError::NotFound(format!(
            "queued message '{message_id}' not found"
        ))));
    }
    tracing::info!(event = "message.dequeued", request_id = request_id_of(&auth), session_id = %id, profile = %auth.active_profile.slug, user_id = %auth.user.id, queued_id = %message_id, reason = "deleted", "message.dequeued");
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/v1/sessions/{id}/queue",
    params(("id" = String, Path, description = "Session ID")),
    responses(
        (status = 200, body = QueueDrainResponse),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
async fn drain_session_queue(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<Json<QueueDrainResponse>, ApiError> {
    let slug = auth.active_profile.slug.clone();
    if state.run_manager.is_session_running(&slug, &id).await {
        return Err(ApiError(ZhermexError::Conflict(
            "a run is already in progress for this session".to_string(),
        )));
    }
    let drained =
        drain_session_queue_now_traced(&state, &slug, &id, trace_from_auth(&auth)).await?;
    let run_id = state.run_manager.active_run_id(&slug, &id).await;
    Ok(Json(QueueDrainResponse { drained, run_id }))
}

#[derive(Debug, Deserialize)]
pub struct StreamQuery {
    pub after_seq: Option<i64>,
}

#[utoipa::path(
    get,
    path = "/api/v1/sessions/{id}/stream",
    params(
        ("id" = String, Path, description = "Session ID"),
        ("after_seq" = Option<i64>, Query, description = "Replay events strictly after this sequence number")
    ),
    responses((status = 200, description = "Server-Sent Events stream of SessionEvent JSON"))
)]
async fn stream_session(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<StreamQuery>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let slug = auth.active_profile.slug.clone();
    let store = state.profile_store(&slug).await?;
    if store.get_session(&id)?.is_none() {
        return Err(ApiError(ZhermexError::NotFound(format!(
            "session '{id}' not found"
        ))));
    }

    let after_seq = query
        .after_seq
        .or_else(|| {
            headers
                .get("last-event-id")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<i64>().ok())
        })
        .unwrap_or(0);

    let req_id = request_id_of(&auth).to_string();
    let profile_slug = slug.clone();
    let session_id = id.clone();
    let user_id = auth.user.id.clone();
    tracing::info!(event = "stream.connected", stream_kind = "session", request_id = %req_id, session_id = %session_id, profile = %profile_slug, user_id = %user_id, after_seq, "stream.connected");

    // Subscribe BEFORE querying SQLite so zero live events can be missed between replay and live tailing.
    let mut rx = state.run_manager.subscribe(&slug, &id).await;
    let initial_replay = store.list_events_after(&id, after_seq)?;

    let disconnect_guard = StreamDisconnectGuard::new(
        "session",
        req_id,
        session_id,
        profile_slug,
        user_id,
        after_seq,
    );

    let stream = async_stream::stream! {
        // Dropped together with the stream on client disconnect, emitting
        // `stream.disconnected` with the final counters.
        let _disconnect_guard = disconnect_guard;
        let mut last_sent_seq = after_seq;

        for ev in initial_replay {
            if ev.seq > last_sent_seq {
                last_sent_seq = ev.seq;
                _disconnect_guard.replayed_events.fetch_add(1, Ordering::Relaxed);
                if let Some(sse) = serialize_sse(&ev) {
                    yield Ok(sse);
                }
            }
        }

        loop {
            match rx.recv().await {
                Ok(ev) => {
                    _disconnect_guard.live_events.fetch_add(1, Ordering::Relaxed);
                    // Ephemeral events carry seq 0: forward them without
                    // advancing the replay cursor.
                    if ev.seq == 0 {
                        if let Some(sse) = serialize_sse(&ev) {
                            yield Ok(sse);
                        }
                    } else if ev.seq > last_sent_seq {
                        last_sent_seq = ev.seq;
                        if let Some(sse) = serialize_sse(&ev) {
                            yield Ok(sse);
                        }
                    }
                }
                Err(RecvError::Lagged(n)) => {
                    _disconnect_guard.lagged_events.fetch_add(n, Ordering::Relaxed);
                    if let Ok(missed) = store.list_events_after(&id, last_sent_seq) {
                        for ev in missed {
                            if ev.seq > last_sent_seq {
                                last_sent_seq = ev.seq;
                                if let Some(sse) = serialize_sse(&ev) {
                                    yield Ok(sse);
                                }
                            }
                        }
                    }
                }
                Err(RecvError::Closed) => break,
            }
        }
    };

    Ok(Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("ping"),
    ))
}

fn serialize_sse(ev: &SessionEvent) -> Option<Event> {
    let json = serde_json::to_string(ev).ok()?;
    let event = Event::default().event(ev.kind.event_type()).data(json);
    // seq 0 is an ephemeral event (not persisted): no id, so a replaying
    // client does not resume from a seq that does not exist.
    Some(if ev.seq > 0 {
        event.id(ev.seq.to_string())
    } else {
        event
    })
}

#[utoipa::path(
    get,
    path = "/api/v1/events",
    responses((status = 200, description = "Server-Sent Events stream of session activity snapshots (JSON SessionActivity), plus an initial snapshot of every active session"))
)]
async fn stream_activities(
    State(state): State<AppState>,
    auth: AuthContext,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let req_id = request_id_of(&auth).to_string();
    let profile_slug = auth.active_profile.slug.clone();
    let user_id = auth.user.id.clone();
    tracing::info!(event = "stream.connected", stream_kind = "activity", request_id = %req_id, session_id = "", profile = %profile_slug, user_id = %user_id, after_seq = 0i64, "stream.connected");

    // All sessions are listed across profiles in the sidebar, so stream the
    // activity of every profile of the user, merged into one channel.
    let profiles = state.global_store.list_profiles_for_user(&auth.user.id)?;
    let mut initial = HashMap::new();
    let mut receivers = Vec::new();
    for profile in profiles {
        if !profile.enabled {
            continue;
        }
        initial.extend(
            state
                .run_manager
                .active_session_activities(&profile.slug)
                .await,
        );
        receivers.push(state.run_manager.subscribe_activities(&profile.slug).await);
    }

    let (tx, mut merged) = tokio::sync::mpsc::unbounded_channel();
    for rx in receivers {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut rx = rx;
            loop {
                // Exit as soon as the SSE client disconnects (all senders
                // dropped), instead of leaking until the next event.
                tokio::select! {
                    _ = tx.closed() => break,
                    recv = rx.recv() => match recv {
                        Ok(snapshot) => {
                            if tx.send(snapshot).is_err() {
                                break;
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            }
        });
    }
    drop(tx);

    let disconnect_guard =
        StreamDisconnectGuard::new("activity", req_id, String::new(), profile_slug, user_id, 0);

    let stream = async_stream::stream! {
        let _disconnect_guard = disconnect_guard;
        // Initial snapshot of every active session so a freshly connected client
        // converges immediately; later updates arrive through the merged channel.
        for (session_id, activity) in initial {
            yield Ok(serialize_activity(&crate::runs::SessionActivity {
                session_id,
                is_running: true,
                activity: Some(activity),
            }));
        }
        while let Some(snapshot) = merged.recv().await {
            _disconnect_guard.live_events.fetch_add(1, Ordering::Relaxed);
            yield Ok(serialize_activity(&snapshot));
        }
    };

    Ok(Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("ping"),
    ))
}

fn serialize_activity(a: &crate::runs::SessionActivity) -> Event {
    let json = serde_json::to_string(a).expect("SessionActivity serializes infallibly");
    Event::default().event("activity").data(json)
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CancelRunResponse {
    pub cancelled: bool,
}

#[utoipa::path(
    post,
    path = "/api/v1/runs/{id}/cancel",
    params(("id" = String, Path, description = "Run ID")),
    responses((status = 200, body = CancelRunResponse))
)]
async fn cancel_run(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<Json<CancelRunResponse>, ApiError> {
    let cancelled = state
        .run_manager
        .cancel_run_scoped(&auth.active_profile.slug, &id)
        .await
        .ok_or_else(|| ApiError(ZhermexError::NotFound(format!("run '{id}' not found"))))?;
    Ok(Json(CancelRunResponse { cancelled }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RegisterLiveActivityRequest {
    pub activity_push_token: String,
    #[serde(default)]
    pub environment: ApnsEnvironment,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LiveActivityRegistrationResponse {
    pub run_id: String,
    pub session_id: String,
    pub registered: bool,
    /// Present when a late token registration targets an already settled run
    /// (`registered: false`), so the app can dismiss its local activity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_status: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/v1/runs/{id}/live-activity",
    params(("id" = String, Path, description = "Active run ID")),
    request_body = RegisterLiveActivityRequest,
    responses(
        (status = 200, body = LiveActivityRegistrationResponse),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
async fn register_run_live_activity(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(run_id): Path<String>,
    Json(req): Json<RegisterLiveActivityRequest>,
) -> Result<Json<LiveActivityRegistrationResponse>, ApiError> {
    let token = normalize_live_activity_token(&req.activity_push_token)?;
    let profile_slug = auth.active_profile.slug.clone();
    let store = state.profile_store(&profile_slug).await?;
    let Some(session_id) = state
        .run_manager
        .active_run_session(&profile_slug, &run_id)
        .await
    else {
        // A short run often settles before ActivityKit delivers its push token
        // asynchronously: return the terminal run status so the client closes
        // its local activity instead of swallowing a bare 404.
        if let Some(run) = store.get_run(&run_id)?
            && run.finished_at.is_some()
        {
            return Ok(Json(LiveActivityRegistrationResponse {
                run_id,
                session_id: run.session_id,
                registered: false,
                run_status: Some(run.status),
            }));
        }
        return Err(ApiError(ZhermexError::NotFound(format!(
            "active run '{run_id}' not found"
        ))));
    };
    let run = store
        .get_run(&run_id)?
        .ok_or_else(|| ApiError(ZhermexError::NotFound(format!("run '{run_id}' not found"))))?;
    let session = store.get_session(&session_id)?.ok_or_else(|| {
        ApiError(ZhermexError::NotFound(format!(
            "session '{session_id}' not found"
        )))
    })?;
    let avatar = state
        .global_store
        .get_profile_for_user(&auth.user.id, &profile_slug)?
        .and_then(|profile| profile.avatar);
    let started_at = run
        .started_at
        .parse::<chrono::DateTime<Utc>>()
        .map(|d| d.timestamp() as f64)
        .unwrap_or_else(|_| Utc::now().timestamp() as f64);
    let registered = state
        .run_manager
        .register_live_activity(
            &profile_slug,
            &session_id,
            &run_id,
            &session.title,
            avatar,
            started_at,
            token,
            req.environment,
        )
        .await;
    if !registered {
        return Err(ApiError(ZhermexError::NotFound(format!(
            "active run '{run_id}' not found"
        ))));
    }
    tracing::info!(
        event = "apns.live_activity_registered",
        request_id = %request_id_of(&auth),
        user_id = %auth.user.id,
        profile = %profile_slug,
        run_id = %run_id,
        session_id = %session_id,
        environment = %req.environment.as_str(),
        "apns.live_activity_registered"
    );
    Ok(Json(LiveActivityRegistrationResponse {
        run_id,
        session_id,
        registered: true,
        run_status: None,
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SubmitRunSecretRequest {
    /// Secret value provided by the user (required unless `cancel: true`). Never logged or persisted.
    #[serde(default)]
    pub value: Option<String>,
    /// Set to `true` to decline/cancel the pending secret request.
    #[serde(default)]
    pub cancel: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SubmitRunSecretResponse {
    pub request_id: String,
    pub name: String,
    pub status: SecretResolutionStatus,
}

#[utoipa::path(
    post,
    path = "/api/v1/runs/{id}/secrets/{request_id}",
    params(
        ("id" = String, Path, description = "Active run ID"),
        ("request_id" = String, Path, description = "Pending secret request ID")
    ),
    request_body = SubmitRunSecretRequest,
    responses(
        (status = 200, body = SubmitRunSecretResponse),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
async fn submit_run_secret(
    State(state): State<AppState>,
    auth: AuthContext,
    Path((run_id, request_id)): Path<(String, String)>,
    Json(req): Json<SubmitRunSecretRequest>,
) -> Result<Json<SubmitRunSecretResponse>, ApiError> {
    if req.cancel {
        let meta = state
            .run_manager
            .cancel_run_secret(&auth.active_profile.slug, &run_id, &request_id)
            .await?;
        return Ok(Json(SubmitRunSecretResponse {
            request_id: meta.request_id,
            name: meta.name,
            status: SecretResolutionStatus::Cancelled,
        }));
    }
    let value = req.value.unwrap_or_default();
    if value.is_empty() {
        return Err(ApiError(ZhermexError::Validation(
            "secret value must not be empty".to_string(),
        )));
    }
    let meta = state
        .run_manager
        .submit_run_secret(&auth.active_profile.slug, &run_id, &request_id, value)
        .await?;
    Ok(Json(SubmitRunSecretResponse {
        request_id: meta.request_id,
        name: meta.name,
        status: SecretResolutionStatus::Provided,
    }))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SecretsListResponse {
    pub provider: SecretsProviderKind,
    pub configured: bool,
    pub secrets: Vec<SecretMetadata>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SecretsListQuery {
    #[serde(default)]
    pub q: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PutSecretRequest {
    /// New secret value. Omit or leave empty to update only `description` on an existing secret.
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteSecretResponse {
    pub deleted: bool,
}

#[utoipa::path(
    get,
    path = "/api/v1/secrets",
    params(("q" = Option<String>, Query, description = "Optional case-insensitive filter across secret names and descriptions")),
    responses((status = 200, body = SecretsListResponse))
)]
async fn list_secrets(
    State(state): State<AppState>,
    auth: AuthContext,
    Query(query): Query<SecretsListQuery>,
) -> Result<Json<SecretsListResponse>, ApiError> {
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let profile_cfg = ProfileConfig::load_or_create(&layout.config_path())?;
    let kind = profile_cfg.tools.secrets.provider;
    if kind == SecretsProviderKind::None {
        return Ok(Json(SecretsListResponse {
            provider: kind,
            configured: false,
            secrets: Vec::new(),
            error: None,
        }));
    }
    let store = state.profile_store(&auth.active_profile.slug).await?;
    match build_secret_provider(&profile_cfg.tools.secrets, &store) {
        Ok(Some(provider)) => match provider.list().await {
            Ok(all_secrets) => {
                let secrets = match query.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    Some(q) => filter_secrets_by_query(all_secrets, q),
                    None => all_secrets,
                };
                Ok(Json(SecretsListResponse {
                    provider: kind,
                    configured: true,
                    secrets,
                    error: None,
                }))
            }
            Err(err) => Ok(Json(SecretsListResponse {
                provider: kind,
                configured: true,
                secrets: Vec::new(),
                error: Some(err.to_string()),
            })),
        },
        Ok(None) => Ok(Json(SecretsListResponse {
            provider: kind,
            configured: false,
            secrets: Vec::new(),
            error: None,
        })),
        Err(err) => Ok(Json(SecretsListResponse {
            provider: kind,
            configured: false,
            secrets: Vec::new(),
            error: Some(err.to_string()),
        })),
    }
}

#[utoipa::path(
    put,
    path = "/api/v1/secrets/{name}",
    params(("name" = String, Path, description = "Secret name")),
    request_body = PutSecretRequest,
    responses(
        (status = 200, body = SecretMetadata),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
async fn put_secret(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(name): Path<String>,
    Json(req): Json<PutSecretRequest>,
) -> Result<Json<SecretMetadata>, ApiError> {
    let name = validate_secret_name(&name)?;
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let profile_cfg = ProfileConfig::load_or_create(&layout.config_path())?;
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let provider = build_secret_provider(&profile_cfg.tools.secrets, &store)?.ok_or_else(|| {
        ApiError(ZhermexError::Validation(
            "persistent secrets provider is disabled (configure tools.secrets.provider first)"
                .to_string(),
        ))
    })?;
    let value = req.value.filter(|v| !v.is_empty());
    if let Some(val) = value {
        provider
            .set(&name, &val, req.description.as_deref())
            .await?;
    } else if req.description.is_some() {
        let updated = provider
            .update_description(&name, req.description.as_deref())
            .await?;
        if !updated {
            return Err(ApiError(ZhermexError::NotFound(format!(
                "secret '{name}' not found"
            ))));
        }
    } else {
        return Err(ApiError(ZhermexError::Validation(
            "secret value must not be empty".to_string(),
        )));
    }
    let req_id = request_id_of(&auth);
    tracing::info!(
        event = "secret.stored",
        request_id = %req_id,
        run_id = "",
        session_id = "",
        profile = %auth.active_profile.slug,
        user_id = %auth.user.id,
        provider = %provider.kind(),
        secret_name = %name,
        actor = "api",
        "secret.stored"
    );
    let meta = provider
        .list()
        .await
        .ok()
        .and_then(|items| items.into_iter().find(|m| m.name == name))
        .unwrap_or(SecretMetadata {
            name,
            description: req.description,
            created_at: None,
            updated_at: Some(Utc::now().to_rfc3339()),
        });
    Ok(Json(meta))
}

#[utoipa::path(
    delete,
    path = "/api/v1/secrets/{name}",
    params(("name" = String, Path, description = "Secret name")),
    responses(
        (status = 200, body = DeleteSecretResponse),
        (status = 400, body = ErrorBody)
    )
)]
async fn delete_secret(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(name): Path<String>,
) -> Result<Json<DeleteSecretResponse>, ApiError> {
    let name = validate_secret_name(&name)?;
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let profile_cfg = ProfileConfig::load_or_create(&layout.config_path())?;
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let provider = build_secret_provider(&profile_cfg.tools.secrets, &store)?.ok_or_else(|| {
        ApiError(ZhermexError::Validation(
            "persistent secrets provider is disabled".to_string(),
        ))
    })?;
    let deleted = provider.delete(&name).await?;
    let req_id = request_id_of(&auth);
    tracing::info!(
        event = "secret.deleted",
        request_id = %req_id,
        run_id = "",
        session_id = "",
        profile = %auth.active_profile.slug,
        user_id = %auth.user.id,
        provider = %provider.kind(),
        secret_name = %name,
        deleted,
        actor = "api",
        "secret.deleted"
    );
    Ok(Json(DeleteSecretResponse { deleted }))
}

#[derive(Debug, Deserialize)]
pub struct SearchSessionsQuery {
    pub q: String,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SessionSearchResult {
    pub session_id: String,
    pub session_title: String,
    pub message_id: String,
    pub snippet: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/sessions/search",
    params(
        ("q" = String, Query, description = "FTS5 query"),
        ("limit" = Option<i64>, Query, description = "Max results (default 20)")
    ),
    responses((status = 200, body = Vec<SessionSearchResult>))
)]
async fn search_sessions(
    State(state): State<AppState>,
    auth: AuthContext,
    Query(query): Query<SearchSessionsQuery>,
) -> Result<Json<Vec<SessionSearchResult>>, ApiError> {
    let q = query.q.trim();
    if q.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let hits = store.search_messages_fts(q, limit)?;
    // One batched query for every hit's session title instead of an N+1.
    let session_ids: Vec<String> = hits.iter().map(|h| h.session_id.clone()).collect();
    let sessions = store.get_sessions_by_ids(&session_ids)?;
    let mut out = Vec::with_capacity(hits.len());
    for hit in hits {
        let title = sessions
            .get(&hit.session_id)
            .map(|s| s.title.clone())
            .unwrap_or_else(|| "Untitled".to_string());
        out.push(SessionSearchResult {
            session_id: hit.session_id,
            session_title: title,
            message_id: hit.message_id,
            snippet: hit.snippet,
        });
    }
    Ok(Json(out))
}

fn parse_memory_target(raw: &str) -> Result<MemoryTarget, ApiError> {
    match raw.to_ascii_lowercase().as_str() {
        "memory" => Ok(MemoryTarget::Memory),
        "user" => Ok(MemoryTarget::User),
        "soul" => Ok(MemoryTarget::Soul),
        _ => Err(ApiError(ZhermexError::Validation(
            "target must be 'memory', 'user', or 'soul'".to_string(),
        ))),
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MemoryResponse {
    pub target: MemoryTarget,
    pub content: String,
    pub chars: usize,
    pub recommended_chars: usize,
}

#[utoipa::path(
    get,
    path = "/api/v1/memory/{target}",
    params(("target" = String, Path, description = "memory | user | soul")),
    responses((status = 200, body = MemoryResponse))
)]
async fn get_memory(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(target): Path<String>,
) -> Result<Json<MemoryResponse>, ApiError> {
    let target = parse_memory_target(&target)?;
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let store = MarkdownMemoryStore::new(layout);
    let content = store.read(target).await?;
    let chars = content.chars().count();
    let recommended_chars = store.recommended_chars_for(target);
    Ok(Json(MemoryResponse {
        target,
        content,
        chars,
        recommended_chars,
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PutMemoryRequest {
    pub content: String,
}

#[utoipa::path(
    put,
    path = "/api/v1/memory/{target}",
    params(("target" = String, Path, description = "memory | user | soul")),
    request_body = PutMemoryRequest,
    responses((status = 200, body = MemoryResponse))
)]
async fn put_memory(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(target): Path<String>,
    Json(req): Json<PutMemoryRequest>,
) -> Result<Json<MemoryResponse>, ApiError> {
    let req_id = request_id_of(&auth);
    let target_str = target.clone();
    let target = parse_memory_target(&target)?;
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let profile_store = state.profile_store(&auth.active_profile.slug).await?;
    let store = MarkdownMemoryStore::new(layout.clone());
    let baseline = capture_memory_baseline(&profile_store, &layout, target)?;
    store.write(target, &req.content).await?;
    if let Some(files) = baseline {
        record_memory_baseline(&profile_store, target, files)?;
    }
    record_memory_revision(
        &profile_store,
        &layout,
        target,
        "updated",
        &RevisionOrigin::api(),
    )?;
    let chars = req.content.chars().count();
    // Length only: memory content is never logged.
    tracing::info!(event = "memory.updated", request_id = %req_id, run_id = "", session_id = "", profile = %auth.active_profile.slug, user_id = %auth.user.id, target = %target_str, chars, actor = "api", "memory.updated");
    let recommended_chars = store.recommended_chars_for(target);
    Ok(Json(MemoryResponse {
        target,
        content: req.content,
        chars,
        recommended_chars,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/skills",
    responses((status = 200, body = Vec<SkillInfo>))
)]
async fn list_skills(
    State(state): State<AppState>,
    auth: AuthContext,
) -> Result<Json<Vec<SkillInfo>>, ApiError> {
    let layout = state.home.profile(&auth.active_profile.slug)?;
    Ok(Json(discover_skill_infos(&layout)))
}

#[utoipa::path(
    get,
    path = "/api/v1/skills/{name}",
    params(("name" = String, Path, description = "Skill slug")),
    responses((status = 200, body = SkillDetail), (status = 404, body = ErrorBody))
)]
async fn get_skill(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(name): Path<String>,
) -> Result<Json<SkillDetail>, ApiError> {
    let layout = state.home.profile(&auth.active_profile.slug)?;
    Ok(Json(read_skill_detail(&layout, &name)?))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PutSkillRequest {
    pub content: String,
}

#[utoipa::path(
    put,
    path = "/api/v1/skills/{name}",
    params(("name" = String, Path, description = "Skill slug")),
    request_body = PutSkillRequest,
    responses((status = 200, body = SkillDetail))
)]
async fn put_skill(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(name): Path<String>,
    Json(req): Json<PutSkillRequest>,
) -> Result<Json<SkillDetail>, ApiError> {
    let req_id = request_id_of(&auth);
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let profile_store = state.profile_store(&auth.active_profile.slug).await?;
    let existed = skill_exists(&layout, &name).unwrap_or(false);
    let detail = write_skill_content(
        &layout,
        &profile_store,
        &name,
        &req.content,
        &RevisionOrigin::api(),
    )?;
    let size_bytes = detail.content.len();
    if existed {
        tracing::info!(event = "skill.updated", request_id = %req_id, run_id = "", session_id = "", profile = %auth.active_profile.slug, user_id = %auth.user.id, skill_slug = %detail.slug, actor = "api", source = "requested", size_bytes = size_bytes, "skill.updated");
    } else {
        tracing::info!(event = "skill.created", request_id = %req_id, run_id = "", session_id = "", profile = %auth.active_profile.slug, user_id = %auth.user.id, skill_slug = %detail.slug, actor = "api", source = "requested", size_bytes = size_bytes, "skill.created");
    }
    Ok(Json(detail))
}

#[utoipa::path(
    delete,
    path = "/api/v1/skills/{name}",
    params(("name" = String, Path, description = "Skill slug")),
    responses((status = 204), (status = 404, body = ErrorBody))
)]
async fn delete_skill(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(name): Path<String>,
) -> Result<StatusCode, ApiError> {
    let req_id = request_id_of(&auth);
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let profile_store = state.profile_store(&auth.active_profile.slug).await?;
    let size_bytes = read_skill_detail(&layout, &name)
        .map(|d| d.content.len())
        .unwrap_or(0);
    if !remove_skill_dir(&layout, &profile_store, &name, &RevisionOrigin::api())? {
        return Err(ApiError(ZhermexError::NotFound(format!(
            "skill '{name}' not found"
        ))));
    }
    tracing::info!(event = "skill.deleted", request_id = %req_id, run_id = "", session_id = "", profile = %auth.active_profile.slug, user_id = %auth.user.id, skill_slug = %name, actor = "api", source = "requested", size_bytes = size_bytes, "skill.deleted");
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ConfigResponse {
    pub profile: ProfileConfig,
    pub global: GlobalConfig,
    pub profile_yaml: String,
    pub global_yaml: String,
    pub providers: Vec<String>,
    pub notifiers: Vec<String>,
    pub code_enabled: bool,
}

fn redact_profile_vault_credentials(cfg: &ProfileConfig) -> ProfileConfig {
    let mut out = cfg.clone();
    let redact_if_literal = |val: &str| -> String {
        let trimmed = val.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") || trimmed.contains("${") {
            trimmed.to_string()
        } else {
            "***REDACTED***".to_string()
        }
    };
    out.tools.secrets.token = redact_if_literal(&out.tools.secrets.token);
    if let Some(ref mut key) = out.tools.secrets.key {
        *key = redact_if_literal(key);
    }
    out
}

fn preserve_redacted_profile_secrets(existing: &ProfileConfig, incoming: &mut ProfileConfig) {
    if incoming.tools.secrets.token == "***REDACTED***" {
        incoming.tools.secrets.token = existing.tools.secrets.token.clone();
    }
    if incoming.tools.secrets.key.as_deref() == Some("***REDACTED***") {
        incoming.tools.secrets.key = existing.tools.secrets.key.clone();
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/config",
    responses((status = 200, body = ConfigResponse))
)]
async fn get_config(
    State(state): State<AppState>,
    auth: AuthContext,
) -> Result<Json<ConfigResponse>, ApiError> {
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let profile_cfg =
        redact_profile_vault_credentials(&ProfileConfig::load_or_create(&layout.config_path())?);
    let profile_yaml = serde_yaml_ng::to_string(&profile_cfg)
        .map_err(|e| ApiError(ZhermexError::Config(e.to_string())))?;

    let global_cfg = state.config.read().await.clone();
    let code_enabled = is_code_enabled(&global_cfg, &profile_cfg);
    let providers = global_cfg.providers.keys().cloned().collect();
    let notifiers = global_cfg.notifiers.keys().cloned().collect();
    let global_redacted = redact_global_config(&global_cfg);
    let global_yaml = serde_yaml_ng::to_string(&global_redacted)
        .map_err(|e| ApiError(ZhermexError::Config(e.to_string())))?;

    Ok(Json(ConfigResponse {
        profile: profile_cfg,
        global: global_redacted,
        profile_yaml,
        global_yaml,
        providers,
        notifiers,
        code_enabled,
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PutConfigRequest {
    pub scope: String,
    #[serde(default)]
    pub yaml: Option<String>,
    #[serde(default)]
    pub profile: Option<ProfileConfig>,
    #[serde(default)]
    pub global: Option<GlobalConfig>,
}

fn preserve_redacted_secrets(existing: &GlobalConfig, incoming: &mut GlobalConfig) {
    for (name, provider) in incoming.providers.iter_mut() {
        if provider.api_key == "***REDACTED***"
            && let Some(prev) = existing.providers.get(name)
        {
            provider.api_key = prev.api_key.clone();
        }
    }
    for (name, notifier) in incoming.notifiers.iter_mut() {
        if let Some(prev) = existing.notifiers.get(name) {
            if notifier.url.ends_with("***") {
                notifier.url = prev.url.clone();
            }
            for (hk, hv) in notifier.headers.iter_mut() {
                if hv == "***REDACTED***"
                    && let Some(prev_v) = prev.headers.get(hk)
                {
                    *hv = prev_v.clone();
                }
            }
            if let (Some(apns), Some(prev_apns)) = (notifier.apns.as_mut(), prev.apns.as_ref())
                && apns.private_key == "***REDACTED***"
            {
                apns.private_key = prev_apns.private_key.clone();
            }
        }
    }
    for (hk, hv) in incoming.observability.otlp.headers.iter_mut() {
        if hv == "***REDACTED***"
            && let Some(prev_v) = existing.observability.otlp.headers.get(hk)
        {
            *hv = prev_v.clone();
        }
    }
    if incoming.integrations.t3_code.token == "***REDACTED***" {
        incoming.integrations.t3_code.token = existing.integrations.t3_code.token.clone();
    }
    if incoming.integrations.github.token == "***REDACTED***" {
        incoming.integrations.github.token = existing.integrations.github.token.clone();
    }
}

#[utoipa::path(
    put,
    path = "/api/v1/config",
    request_body = PutConfigRequest,
    responses((status = 200, body = ConfigResponse), (status = 400, body = ErrorBody))
)]
async fn put_config(
    State(state): State<AppState>,
    auth: AuthContext,
    Json(req): Json<PutConfigRequest>,
) -> Result<Json<ConfigResponse>, ApiError> {
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let req_id = request_id_of(&auth);
    let scope_str = req.scope.clone();
    let (changed_keys, backup_str) = match req.scope.as_str() {
        "profile" => {
            let mut parsed: ProfileConfig = if let Some(p) = req.profile {
                p
            } else if let Some(yaml) = req.yaml {
                serde_yaml_ng::from_str(&yaml).map_err(|e| {
                    ApiError(ZhermexError::Validation(format!(
                        "invalid profile YAML: {e}"
                    )))
                })?
            } else {
                return Err(ApiError(ZhermexError::Validation(
                    "either 'profile' or 'yaml' is required".to_string(),
                )));
            };
            let before = ProfileConfig::load_or_create(&layout.config_path())?;
            preserve_redacted_profile_secrets(&before, &mut parsed);
            let before_val = serde_json::to_value(&before)
                .map_err(|e| ApiError(ZhermexError::Config(e.to_string())))?;
            let after_val = serde_json::to_value(&parsed)
                .map_err(|e| ApiError(ZhermexError::Config(e.to_string())))?;
            let changed_keys = diff_json_keys(&before_val, &after_val).join(",");
            let backup_path = parsed.save(&layout.config_path(), Some(&layout.backups_dir()))?;
            let backup_str = backup_path
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            (changed_keys, backup_str)
        }
        "global" => {
            if auth.user.role != UserRole::Admin {
                return Err(ApiError(ZhermexError::Forbidden(
                    "admin role required to edit global config.yaml".to_string(),
                )));
            }
            let mut parsed: GlobalConfig = if let Some(g) = req.global {
                g
            } else if let Some(yaml) = req.yaml {
                serde_yaml_ng::from_str(&yaml).map_err(|e| {
                    ApiError(ZhermexError::Validation(format!(
                        "invalid global YAML: {e}"
                    )))
                })?
            } else {
                return Err(ApiError(ZhermexError::Validation(
                    "either 'global' or 'yaml' is required".to_string(),
                )));
            };
            let before_val = {
                let existing = state.config.read().await;
                let val = serde_json::to_value(&*existing)
                    .map_err(|e| ApiError(ZhermexError::Config(e.to_string())))?;
                preserve_redacted_secrets(&existing, &mut parsed);
                val
            };
            parsed.server.public_url = parsed
                .server
                .public_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            if let Some(ref raw_url) = parsed.server.public_url
                && !raw_url.contains("${")
                && normalize_public_url(raw_url).is_none()
            {
                return Err(ApiError(ZhermexError::Validation(
                    "server.public_url must start with http:// or https://".to_string(),
                )));
            }
            if parsed.uploads.max_file_bytes == 0
                || parsed.uploads.max_files_per_message == 0
                || parsed.uploads.max_message_total_bytes == 0
            {
                return Err(ApiError(ZhermexError::Validation(
                    "uploads limits must be greater than zero".to_string(),
                )));
            }
            let backup_path =
                parsed.save(&state.home.config_path(), Some(&state.home.backups_dir()))?;
            let after_val = serde_json::to_value(&parsed)
                .map_err(|e| ApiError(ZhermexError::Config(e.to_string())))?;
            let changed_keys = diff_json_keys(&before_val, &after_val).join(",");
            let backup_str = backup_path
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            *state.config.write().await = parsed;
            (changed_keys, backup_str)
        }
        _ => {
            return Err(ApiError(ZhermexError::Validation(
                "scope must be 'profile' or 'global'".to_string(),
            )));
        }
    };

    // Key names only: config values are never logged (secrets).
    tracing::info!(event = "config.patched", request_id = %req_id, run_id = "", session_id = "", profile = %auth.active_profile.slug, user_id = %auth.user.id, scope = %scope_str, changed_keys = %changed_keys, backup_path = %backup_str, actor = "api", "config.patched");

    get_config(State(state), auth).await
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TestNotifyRequest {
    #[serde(default)]
    pub notifier: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TestNotifyResponse {
    pub sent: bool,
    pub notifier: String,
}

#[utoipa::path(
    post,
    path = "/api/v1/notify/test",
    request_body = TestNotifyRequest,
    responses((status = 200, body = TestNotifyResponse), (status = 400, body = ErrorBody))
)]
async fn test_notify(
    State(state): State<AppState>,
    auth: AuthContext,
    Json(req): Json<TestNotifyRequest>,
) -> Result<Json<TestNotifyResponse>, ApiError> {
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let profile_cfg = ProfileConfig::load_or_create(&layout.config_path())?;
    let requested = req.notifier.or(profile_cfg.notifications.default_notifier);

    let (name, cfg, server_cfg) = {
        let global = state.config.read().await;
        let server_cfg = global.server.clone();
        if let Some(n) = requested {
            let c = global.notifiers.get(&n).cloned().ok_or_else(|| {
                ApiError(ZhermexError::NotFound(format!(
                    "notifier '{n}' not found in config.yaml"
                )))
            })?;
            (n, c, server_cfg)
        } else {
            let (k, v) = global
                .notifiers
                .iter()
                .next()
                .map(|(k, v)| (k.clone(), v.clone()))
                .ok_or_else(|| {
                    ApiError(ZhermexError::Validation(
                        "no notifier configured in config.yaml".to_string(),
                    ))
                })?;
            (k, v, server_cfg)
        }
    };

    let secret_provider = state
        .profile_store(&auth.active_profile.slug)
        .await
        .ok()
        .and_then(|st| {
            build_secret_provider(&profile_cfg.tools.secrets, &st)
                .ok()
                .flatten()
        });
    let cfg = resolve_notifier_config_secrets(secret_provider.as_deref(), &cfg).await;

    let req_id = request_id_of(&auth).to_string();
    let started = Instant::now();
    let default_body = match cfg.kind {
        NotifierKind::Apns => "iOS APNs push notification is working.",
        NotifierKind::Webhook => "Webhook notification is working.",
    };
    let msg = Notification {
        title: req.title.unwrap_or_else(|| "Zhermex Test".to_string()),
        body: req.body.unwrap_or_else(|| default_body.to_string()),
        url: cfg.build_home_url(&server_cfg, &auth.active_profile.slug),
        group: Some("Zhermex".to_string()),
    };
    let target = NotifyTarget {
        global_store: &state.global_store,
        user_id: Some(auth.user.id.as_str()),
        profile_slug: &auth.active_profile.slug,
    };
    let expected_kind = notifier_kind_str(cfg.kind);
    match send_notification_checked(&cfg, msg, Some(&target)).await {
        Ok((notifier_kind, status_code)) => {
            tracing::info!(
                event = "notification.sent",
                trigger = "test",
                notifier = %name,
                notifier_kind,
                status = status_code,
                duration_ms = started.elapsed().as_millis() as u64,
                request_id = %req_id,
                run_id = "",
                session_id = "",
                profile = %auth.active_profile.slug,
                user_id = %auth.user.id,
                source = "chat",
                "notification.sent"
            );
            Ok(Json(TestNotifyResponse {
                sent: true,
                notifier: name,
            }))
        }
        Err(err) => {
            let duration_ms = started.elapsed().as_millis() as u64;
            tracing::warn!(
                event = "notification.failed",
                trigger = "test",
                notifier = %name,
                notifier_kind = expected_kind,
                error_class = err.error_class(),
                error = %err,
                status = 0u16,
                duration_ms,
                request_id = %req_id,
                run_id = "",
                session_id = "",
                profile = %auth.active_profile.slug,
                user_id = %auth.user.id,
                source = "chat",
                "notification.failed"
            );
            Err(ApiError::from(err))
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ApnsDevicesResponse {
    pub devices: Vec<ApnsDeviceRecord>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RegisterApnsDeviceRequest {
    pub device_token: String,
    #[serde(default)]
    pub environment: ApnsEnvironment,
    #[serde(default)]
    pub push_to_start_token: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/v1/devices/apns",
    responses((status = 200, body = ApnsDevicesResponse))
)]
async fn list_apns_devices(
    State(state): State<AppState>,
    auth: AuthContext,
) -> Result<Json<ApnsDevicesResponse>, ApiError> {
    let devices = state
        .global_store
        .list_apns_devices_for_user(&auth.user.id)?;
    Ok(Json(ApnsDevicesResponse { devices }))
}

#[utoipa::path(
    post,
    path = "/api/v1/devices/apns",
    request_body = RegisterApnsDeviceRequest,
    responses((status = 200, body = ApnsDeviceRecord), (status = 400, body = ErrorBody))
)]
async fn register_apns_device(
    State(state): State<AppState>,
    auth: AuthContext,
    Json(req): Json<RegisterApnsDeviceRequest>,
) -> Result<Json<ApnsDeviceRecord>, ApiError> {
    let record = state.global_store.upsert_apns_device(
        &auth.user.id,
        &req.device_token,
        req.environment,
        req.push_to_start_token.as_deref(),
        req.label.as_deref(),
    )?;
    tracing::info!(
        event = "apns.device_registered",
        request_id = %request_id_of(&auth),
        user_id = %auth.user.id,
        profile = %auth.active_profile.slug,
        device_id = %record.id,
        environment = %record.environment.as_str(),
        "apns.device_registered"
    );
    Ok(Json(record))
}

#[utoipa::path(
    delete,
    path = "/api/v1/devices/apns/{token}",
    params(("token" = String, Path, description = "APNs device token or device record ID")),
    responses((status = 204), (status = 404, body = ErrorBody))
)]
async fn delete_apns_device(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(token): Path<String>,
) -> Result<StatusCode, ApiError> {
    let deleted = state
        .global_store
        .delete_apns_device_for_user(&auth.user.id, &token)?;
    if !deleted {
        return Err(ApiError(ZhermexError::NotFound(
            "APNs device not found".to_string(),
        )));
    }
    tracing::info!(
        event = "apns.device_deleted",
        request_id = %request_id_of(&auth),
        user_id = %auth.user.id,
        profile = %auth.active_profile.slug,
        "apns.device_deleted"
    );
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProviderModelsResponse {
    pub provider: String,
    pub supported: bool,
    pub models: Vec<ProviderModelInfo>,
    pub error: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/v1/providers/{name}/models",
    params(("name" = String, Path, description = "Provider name from config.yaml")),
    responses((status = 200, body = ProviderModelsResponse), (status = 404, body = ErrorBody))
)]
async fn list_provider_models(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(name): Path<String>,
) -> Result<Json<ProviderModelsResponse>, ApiError> {
    // Only expose model lists for providers the active profile actually uses;
    // otherwise any account could probe the global config.
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let profile_cfg = ProfileConfig::load_or_create(&layout.config_path())?;
    let allowed = profile_cfg.model.provider == name
        || profile_cfg
            .vision_model
            .as_ref()
            .is_some_and(|m| m.provider == name);
    if !allowed {
        return Err(ApiError(ZhermexError::NotFound(format!(
            "provider '{name}' not found in profile config"
        ))));
    }

    let provider_cfg = {
        let global = state.config.read().await;
        global.providers.get(&name).cloned().ok_or_else(|| {
            ApiError(ZhermexError::NotFound(format!(
                "provider '{name}' not found in config.yaml"
            )))
        })?
    };

    let secret_provider = state
        .profile_store(&auth.active_profile.slug)
        .await
        .ok()
        .and_then(|st| {
            build_secret_provider(&profile_cfg.tools.secrets, &st)
                .ok()
                .flatten()
        });
    let provider_cfg =
        resolve_provider_config_secrets(secret_provider.as_deref(), &provider_cfg).await;

    let client = match state.get_or_build_provider(&name, &provider_cfg).await {
        Ok(c) => c,
        Err(e) => {
            return Ok(Json(ProviderModelsResponse {
                provider: name,
                supported: false,
                models: Vec::new(),
                error: Some(e.to_string()),
            }));
        }
    };

    match client.list_models().await {
        Ok(models) => Ok(Json(ProviderModelsResponse {
            provider: name,
            supported: !models.is_empty(),
            models,
            error: None,
        })),
        Err(e) => Ok(Json(ProviderModelsResponse {
            provider: name,
            supported: false,
            models: Vec::new(),
            error: Some(e.to_string()),
        })),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/mcp",
    responses((status = 200, body = Vec<McpServerStatus>))
)]
async fn list_mcp_servers(
    State(state): State<AppState>,
    auth: AuthContext,
) -> Result<Json<Vec<McpServerStatus>>, ApiError> {
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let cfg = ProfileConfig::load_or_create(&layout.config_path())?;
    let statuses = state
        .mcp_manager
        .status_for_profile(&auth.active_profile.slug, &cfg.mcp_servers)
        .await;
    Ok(Json(statuses))
}

#[utoipa::path(
    post,
    path = "/api/v1/mcp/reload",
    responses((status = 200, body = Vec<McpServerStatus>))
)]
async fn reload_mcp_servers(
    State(state): State<AppState>,
    auth: AuthContext,
) -> Result<Json<Vec<McpServerStatus>>, ApiError> {
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let raw_cfg = ProfileConfig::load_or_create(&layout.config_path())?;
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let secret_provider = build_secret_provider(&raw_cfg.tools.secrets, &store)
        .ok()
        .flatten();
    let cfg = resolve_profile_config_secrets(secret_provider.as_deref(), &raw_cfg).await;
    let statuses = state
        .mcp_manager
        .reload_profile(&auth.active_profile.slug, &cfg.mcp_servers, &cfg.env)
        .await;
    Ok(Json(statuses))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateCronRequest {
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub schedule: String,
    #[serde(default = "default_tz")]
    pub timezone: String,
    pub payload: CronPayload,
    #[serde(default)]
    pub notify_policy: CronNotifyPolicy,
    #[serde(default)]
    pub notifier_name: Option<String>,
    #[serde(default)]
    pub notify_group: Option<String>,
    #[serde(default)]
    pub hide_from_sessions: bool,
}

fn default_true() -> bool {
    true
}

fn default_tz() -> String {
    "UTC".to_string()
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateCronRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub schedule: Option<String>,
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default)]
    pub payload: Option<CronPayload>,
    #[serde(default)]
    pub notify_policy: Option<CronNotifyPolicy>,
    /// Absent = unchanged, null or empty string = reset to profile default, string = set.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub notifier_name: Option<Option<String>>,
    /// Absent = unchanged, null or empty string = reset to "Zhermex Crons", string = set.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub notify_group: Option<Option<String>>,
    #[serde(default)]
    pub hide_from_sessions: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CronDetailResponse {
    pub cron: CronRecord,
    pub runs: Vec<CronRunRecord>,
    pub is_running: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TriggerCronResponse {
    pub triggered: bool,
    pub cron_id: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/crons",
    responses((status = 200, body = Vec<CronRecord>))
)]
async fn list_crons(
    State(state): State<AppState>,
    auth: AuthContext,
) -> Result<Json<Vec<CronRecord>>, ApiError> {
    let store = state.profile_store(&auth.active_profile.slug).await?;
    Ok(Json(store.list_crons()?))
}

#[utoipa::path(
    post,
    path = "/api/v1/crons",
    request_body = CreateCronRequest,
    responses((status = 201, body = CronRecord), (status = 400, body = ErrorBody))
)]
async fn create_cron(
    State(state): State<AppState>,
    auth: AuthContext,
    Json(req): Json<CreateCronRequest>,
) -> Result<(StatusCode, Json<CronRecord>), ApiError> {
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let cron = store.create_cron(CreateCronInput {
        name: req.name,
        enabled: req.enabled,
        schedule: req.schedule,
        timezone: req.timezone,
        payload: req.payload,
        notify_policy: req.notify_policy,
        notifier_name: req.notifier_name,
        notify_group: req.notify_group,
        hide_from_sessions: req.hide_from_sessions,
    })?;
    Ok((StatusCode::CREATED, Json(cron)))
}

#[utoipa::path(
    get,
    path = "/api/v1/crons/{id}",
    params(("id" = String, Path, description = "Cron ID")),
    responses((status = 200, body = CronDetailResponse), (status = 404, body = ErrorBody))
)]
async fn get_cron(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<Json<CronDetailResponse>, ApiError> {
    let slug = &auth.active_profile.slug;
    let store = state.profile_store(slug).await?;
    let cron = store
        .get_cron(&id)?
        .ok_or_else(|| ApiError(ZhermexError::NotFound(format!("cron '{id}' not found"))))?;
    let runs = store.list_cron_runs(&id, 25)?;
    let is_running = state.cron_engine.is_running(slug, &id).await;
    Ok(Json(CronDetailResponse {
        cron,
        runs,
        is_running,
    }))
}

#[utoipa::path(
    patch,
    path = "/api/v1/crons/{id}",
    params(("id" = String, Path, description = "Cron ID")),
    request_body = UpdateCronRequest,
    responses((status = 200, body = CronRecord), (status = 404, body = ErrorBody))
)]
async fn update_cron(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
    Json(req): Json<UpdateCronRequest>,
) -> Result<Json<CronRecord>, ApiError> {
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let normalize_patch = |field: Option<Option<String>>| {
        field.map(|opt| {
            opt.and_then(|s| {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            })
        })
    };
    let notifier_patch = normalize_patch(req.notifier_name);
    let notify_group_patch = normalize_patch(req.notify_group);
    let updated = store
        .update_cron(
            &id,
            UpdateCronInput {
                name: req.name,
                enabled: req.enabled,
                schedule: req.schedule,
                timezone: req.timezone,
                payload: req.payload,
                notify_policy: req.notify_policy,
                notifier_name: notifier_patch,
                notify_group: notify_group_patch,
                hide_from_sessions: req.hide_from_sessions,
            },
        )?
        .ok_or_else(|| ApiError(ZhermexError::NotFound(format!("cron '{id}' not found"))))?;
    Ok(Json(updated))
}

#[utoipa::path(
    delete,
    path = "/api/v1/crons/{id}",
    params(("id" = String, Path, description = "Cron ID")),
    responses((status = 204), (status = 404, body = ErrorBody))
)]
async fn delete_cron(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let store = state.profile_store(&auth.active_profile.slug).await?;
    if !store.delete_cron(&id)? {
        return Err(ApiError(ZhermexError::NotFound(format!(
            "cron '{id}' not found"
        ))));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/v1/crons/{id}/run",
    params(("id" = String, Path, description = "Cron ID")),
    responses(
        (status = 202, body = TriggerCronResponse),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
async fn run_cron_now(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<TriggerCronResponse>), ApiError> {
    state
        .cron_engine
        .trigger_now_traced(
            state.clone(),
            auth.active_profile.slug.clone(),
            id.clone(),
            trace_from_auth(&auth),
        )
        .await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(TriggerCronResponse {
            triggered: true,
            cron_id: id,
        }),
    ))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CompactSessionResponse {
    pub compacted: bool,
    pub compacted_messages: usize,
    pub summary: Option<String>,
    pub summary_through_message_id: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/v1/sessions/{id}/compact",
    params(("id" = String, Path, description = "Session ID")),
    responses(
        (status = 200, body = CompactSessionResponse),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
async fn compact_session(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<Json<CompactSessionResponse>, ApiError> {
    let outcome = compact_session_now_traced(
        &state,
        &auth.active_profile.slug,
        &id,
        trace_from_auth(&auth),
    )
    .await?;
    Ok(Json(CompactSessionResponse {
        compacted: outcome.compacted,
        compacted_messages: outcome.compacted_messages,
        summary: outcome.summary,
        summary_through_message_id: outcome.summary_through_message_id,
    }))
}

#[derive(Debug, Deserialize)]
pub struct StatsQuery {
    pub from: Option<String>,
    pub to: Option<String>,
    pub days: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UsageStatsResponse {
    pub profile: String,
    pub from: String,
    pub to: String,
    pub totals: UsageTotals,
    pub by_source: SourceSplitStats,
    pub daily: Vec<DailyUsagePoint>,
    pub by_model: Vec<ModelUsageStat>,
    pub tools: Vec<ToolUsageStat>,
    pub mcp_servers: Vec<McpServerUsageStat>,
}

fn normalize_bound_start(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() == 10 && trimmed.as_bytes()[4] == b'-' && trimmed.as_bytes()[7] == b'-' {
        format!("{trimmed}T00:00:00Z")
    } else {
        trimmed.to_string()
    }
}

fn normalize_bound_end(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() == 10 && trimmed.as_bytes()[4] == b'-' && trimmed.as_bytes()[7] == b'-' {
        format!("{trimmed}T23:59:59.999999999Z")
    } else {
        trimmed.to_string()
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/stats",
    params(
        ("from" = Option<String>, Query, description = "Inclusive start timestamp (RFC3339 or YYYY-MM-DD)"),
        ("to" = Option<String>, Query, description = "Inclusive end timestamp (RFC3339 or YYYY-MM-DD)"),
        ("days" = Option<i64>, Query, description = "Lookback window in days when 'from' is omitted (default 30; 0 for all time)")
    ),
    responses((status = 200, body = UsageStatsResponse))
)]
async fn get_usage_stats(
    State(state): State<AppState>,
    auth: AuthContext,
    Query(query): Query<StatsQuery>,
) -> Result<Json<UsageStatsResponse>, ApiError> {
    let now = Utc::now();
    let to_iso = query
        .to
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(normalize_bound_end)
        .unwrap_or_else(|| now.to_rfc3339());

    let from_iso = if let Some(raw_from) = query
        .from
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        normalize_bound_start(raw_from)
    } else {
        let days = query.days.unwrap_or(30);
        if days <= 0 {
            "1970-01-01T00:00:00Z".to_string()
        } else {
            (now - ChronoDuration::days(days.clamp(1, 3650))).to_rfc3339()
        }
    };

    let slug = auth.active_profile.slug.clone();
    let store = state.profile_store(&slug).await?;
    let pricing = state
        .config
        .read()
        .await
        .observability
        .model_pricing
        .clone();

    let report = store.query_usage_stats(&from_iso, &to_iso, &pricing)?;
    Ok(Json(UsageStatsResponse {
        profile: slug,
        from: report.from,
        to: report.to,
        totals: report.totals,
        by_source: report.by_source,
        daily: report.daily,
        by_model: report.by_model,
        tools: report.tools,
        mcp_servers: report.mcp_servers,
    }))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ActiveRunsHealth {
    pub profile_count: usize,
    pub total_count: usize,
    pub active_session_ids: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct McpServerHealthItem {
    pub name: String,
    pub enabled: bool,
    pub connected: bool,
    pub tools_count: usize,
    pub error: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct McpHealthSummary {
    pub total: usize,
    pub enabled: usize,
    pub connected: usize,
    pub failed: usize,
    pub servers: Vec<McpServerHealthItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct StorageHealthSummary {
    pub global_db_bytes: u64,
    pub profile_db_bytes: u64,
    pub profile_sessions_count: i64,
    pub profile_messages_count: i64,
    pub profile_runs_count: i64,
    pub run_events_count: i64,
    pub freelist_pages: u64,
    pub free_bytes: u64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ScheduledCronItem {
    pub id: String,
    pub name: String,
    pub kind: CronKind,
    pub schedule: String,
    pub timezone: String,
    pub next_run_at: String,
    pub last_status: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CronsHealthSummary {
    pub total: usize,
    pub enabled: usize,
    pub running: usize,
    pub next_scheduled: Vec<ScheduledCronItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ObservabilityHealthSummary {
    pub log_format: LogFormat,
    pub otlp_enabled: bool,
    pub otlp_protocol: OtlpProtocol,
    pub otlp_service_name: String,
    pub otlp_capture_content: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthDetailsResponse {
    pub status: String,
    pub version: String,
    pub uptime_secs: u64,
    pub profile: String,
    pub active_runs: ActiveRunsHealth,
    pub mcp: McpHealthSummary,
    pub storage: StorageHealthSummary,
    pub crons: CronsHealthSummary,
    pub observability: ObservabilityHealthSummary,
}

fn sqlite_bundle_bytes(db_path: &FsPath) -> u64 {
    let mut total = std::fs::metadata(db_path).map(|m| m.len()).unwrap_or(0);
    for suffix in ["-wal", "-shm"] {
        let mut os = db_path.as_os_str().to_os_string();
        os.push(suffix);
        total += std::fs::metadata(FsPath::new(&os))
            .map(|m| m.len())
            .unwrap_or(0);
    }
    total
}

#[utoipa::path(
    get,
    path = "/api/v1/health/details",
    responses((status = 200, body = HealthDetailsResponse))
)]
async fn health_details(
    State(state): State<AppState>,
    auth: AuthContext,
) -> Result<Json<HealthDetailsResponse>, ApiError> {
    let slug = auth.active_profile.slug;
    let layout = state.home.profile(&slug)?;
    let store = state.profile_store(&slug).await?;
    let profile_cfg = ProfileConfig::load_or_create(&layout.config_path())?;

    let active_session_ids = state.run_manager.active_session_ids(&slug).await;
    let total_active_runs = state.run_manager.active_runs_count().await;

    let mcp_statuses = state
        .mcp_manager
        .status_for_profile(&slug, &profile_cfg.mcp_servers)
        .await;
    let mcp_enabled = mcp_statuses.iter().filter(|s| s.enabled).count();
    let mcp_connected = mcp_statuses.iter().filter(|s| s.connected).count();
    let mcp_failed = mcp_statuses
        .iter()
        .filter(|s| s.enabled && !s.connected && s.error.is_some())
        .count();
    let mcp_items: Vec<McpServerHealthItem> = mcp_statuses
        .into_iter()
        .map(|s| McpServerHealthItem {
            name: s.name,
            enabled: s.enabled,
            connected: s.connected,
            tools_count: s.tools.len(),
            error: s.error,
        })
        .collect();

    let storage_stats = store.storage_stats()?;
    let global_db_bytes = sqlite_bundle_bytes(&state.home.global_db_path());
    let profile_db_bytes = sqlite_bundle_bytes(&layout.state_db_path());

    let crons = store.list_crons()?;
    let crons_total = crons.len();
    let crons_enabled = crons.iter().filter(|c| c.enabled).count();
    let crons_running = state.cron_engine.active_crons_count(&slug).await;
    let mut next_scheduled: Vec<ScheduledCronItem> = crons
        .into_iter()
        .filter_map(|c| {
            let next_run_at = c.enabled.then_some(c.next_run_at).flatten()?;
            Some(ScheduledCronItem {
                id: c.id,
                name: c.name,
                kind: c.kind,
                schedule: c.schedule,
                timezone: c.timezone,
                next_run_at,
                last_status: c.last_status,
            })
        })
        .collect();
    next_scheduled.sort_by(|a, b| a.next_run_at.cmp(&b.next_run_at));
    next_scheduled.truncate(10);

    let (log_format, otlp) = {
        let cfg = state.config.read().await;
        (cfg.server.log_format, cfg.observability.otlp.clone())
    };

    Ok(Json(HealthDetailsResponse {
        status: "ok".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        uptime_secs: state.started_at.elapsed().as_secs(),
        profile: slug,
        active_runs: ActiveRunsHealth {
            profile_count: active_session_ids.len(),
            total_count: total_active_runs,
            active_session_ids,
        },
        mcp: McpHealthSummary {
            total: mcp_items.len(),
            enabled: mcp_enabled,
            connected: mcp_connected,
            failed: mcp_failed,
            servers: mcp_items,
        },
        storage: StorageHealthSummary {
            global_db_bytes,
            profile_db_bytes,
            profile_sessions_count: storage_stats.sessions_count,
            profile_messages_count: storage_stats.messages_count,
            profile_runs_count: storage_stats.runs_count,
            run_events_count: storage_stats.run_events_count,
            freelist_pages: storage_stats.freelist_pages,
            free_bytes: storage_stats.free_bytes,
        },
        crons: CronsHealthSummary {
            total: crons_total,
            enabled: crons_enabled,
            running: crons_running,
            next_scheduled,
        },
        observability: ObservabilityHealthSummary {
            log_format,
            otlp_enabled: otlp.enabled,
            otlp_protocol: otlp.protocol,
            otlp_service_name: otlp.resolved_service_name(),
            otlp_capture_content: otlp.capture_content,
        },
    }))
}
