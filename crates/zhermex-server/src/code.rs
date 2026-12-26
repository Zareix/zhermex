use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Query, State};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use zhermex_core::code::{
    CodeCycleReport, CodeLaunchOutcome, CodeTestResult, CodeThreadLaunch, CodeThreadLaunchOutcome,
    CodeTier, EvaluatedIssue, TierPreference, WorkerSkillInfo,
};
use zhermex_core::config::{
    GitHubIntegrationConfig, ProfileConfig, T3CodeIntegrationConfig, is_code_enabled,
};
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::{ProfileRecord, UserRole};
use zhermex_tools::code::engine::{
    CodeEngine, LaunchIssueOptions, LaunchThreadOptions, RunCycleOptions,
};
use zhermex_tools::code::{build_code_engine, test_code_connections as probe_code_connections};
use zhermex_tools::secrets::build_secret_provider;

use crate::auth::AuthContext;
use crate::error::{ApiError, ErrorBody};
use crate::state::AppState;

/// Computes whether the Code surface is active for a given profile slug.
pub async fn is_code_enabled_for_profile(state: &AppState, profile_slug: &str) -> bool {
    let global = state.config.read().await.clone();
    if !global.integrations.is_code_configured() {
        return false;
    }
    let Ok(layout) = state.home.profile(profile_slug) else {
        return false;
    };
    let Ok(profile) = ProfileConfig::load_or_create(&layout.config_path()) else {
        return false;
    };
    is_code_enabled(&global, &profile)
}

/// Computes Code availability for each user profile, keyed by profile slug.
pub async fn code_enabled_by_profile(
    state: &AppState,
    profiles: &[ProfileRecord],
) -> BTreeMap<String, bool> {
    let global = state.config.read().await.clone();
    let integrations_ok = global.integrations.is_code_configured();
    let mut map = BTreeMap::new();
    for profile in profiles {
        let enabled = if !integrations_ok {
            false
        } else if let Ok(layout) = state.home.profile(&profile.slug)
            && let Ok(cfg) = ProfileConfig::load_or_create(&layout.config_path())
        {
            is_code_enabled(&global, &cfg)
        } else {
            false
        };
        map.insert(profile.slug.clone(), enabled);
    }
    map
}

/// Builds a `CodeEngine` for a profile, honoring test overrides if installed on `AppState`.
pub async fn build_server_code_engine(state: &AppState, profile_slug: &str) -> Result<CodeEngine> {
    let layout = state.home.profile(profile_slug)?;
    let profile_cfg = ProfileConfig::load_or_create(&layout.config_path())?;
    let store = state.profile_store(profile_slug).await?;
    if let Some((tracker, worker)) = state.code_overrides() {
        if profile_cfg.code.repos.is_empty() {
            return Err(ZhermexError::Config(
                "code.repos is not configured for this profile".to_string(),
            ));
        }
        return Ok(CodeEngine::new(tracker, worker, store, profile_cfg.code));
    }
    let global_cfg = state.config.read().await.clone();
    let secret_provider = build_secret_provider(&profile_cfg.tools.secrets, &store)
        .ok()
        .flatten();
    build_code_engine(&global_cfg, &profile_cfg, store, secret_provider.as_deref()).await
}

#[derive(Debug, Deserialize)]
pub struct ListCodeIssuesQuery {
    #[serde(default)]
    pub repo: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CodeIssuesResponse {
    pub issues: Vec<EvaluatedIssue>,
    pub repo_errors: Vec<String>,
    pub scanned_at: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CodeLaunchRequest {
    pub repo: String,
    pub issue_number: u64,
    #[serde(default)]
    pub tier: TierPreference,
    #[serde(default)]
    pub force: bool,
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct CodeRunRequest {
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub max_per_run: Option<usize>,
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub tier: TierPreference,
}

#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct CodeTestRequest {
    #[serde(default)]
    pub t3_code: Option<T3CodeIntegrationConfig>,
    #[serde(default)]
    pub github: Option<GitHubIntegrationConfig>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CodeThreadLaunchRequest {
    pub repo: String,
    pub title: String,
    pub prompt: String,
    #[serde(default)]
    pub tier: CodeTier,
    #[serde(default)]
    pub base_ref: Option<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Debug, Deserialize)]
pub struct ListCodeThreadsQuery {
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub include_settled: bool,
}

#[derive(Debug, Deserialize)]
pub struct ListCodeSkillsQuery {
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub tier: Option<CodeTier>,
}

#[utoipa::path(
    get,
    path = "/api/v1/code/issues",
    params(("repo" = Option<String>, Query, description = "Optional repository filter (owner/name)")),
    responses(
        (status = 200, body = CodeIssuesResponse),
        (status = 400, body = ErrorBody)
    )
)]
pub async fn list_code_issues(
    State(state): State<AppState>,
    auth: AuthContext,
    Query(query): Query<ListCodeIssuesQuery>,
) -> std::result::Result<Json<CodeIssuesResponse>, ApiError> {
    let engine = build_server_code_engine(&state, &auth.active_profile.slug).await?;
    let repo_filter = query
        .repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let (issues, repo_errors) = engine.scan_repos(repo_filter).await?;
    Ok(Json(CodeIssuesResponse {
        issues,
        repo_errors,
        scanned_at: Utc::now().to_rfc3339(),
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/code/launch",
    request_body = CodeLaunchRequest,
    responses(
        (status = 200, body = CodeLaunchOutcome),
        (status = 400, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub async fn launch_code_issue(
    State(state): State<AppState>,
    auth: AuthContext,
    Json(req): Json<CodeLaunchRequest>,
) -> std::result::Result<Json<CodeLaunchOutcome>, ApiError> {
    let engine = build_server_code_engine(&state, &auth.active_profile.slug).await?;
    let outcome = engine
        .launch_issue(LaunchIssueOptions {
            repo: req.repo,
            issue_number: req.issue_number,
            tier: req.tier,
            dry_run: req.dry_run,
            force: req.force,
        })
        .await?;
    Ok(Json(outcome))
}

#[utoipa::path(
    post,
    path = "/api/v1/code/run",
    request_body = CodeRunRequest,
    responses(
        (status = 200, body = CodeCycleReport),
        (status = 400, body = ErrorBody)
    )
)]
pub async fn run_code_cycle(
    State(state): State<AppState>,
    auth: AuthContext,
    body: Option<Json<CodeRunRequest>>,
) -> std::result::Result<Json<CodeCycleReport>, ApiError> {
    let req = body.map(|Json(v)| v).unwrap_or_default();
    let engine = build_server_code_engine(&state, &auth.active_profile.slug).await?;
    let report = engine
        .run_cycle(RunCycleOptions {
            dry_run: req.dry_run,
            max_per_run: req.max_per_run,
            repo_filter: req.repo,
            tier_override: req.tier,
        })
        .await?;
    Ok(Json(report))
}

#[utoipa::path(
    post,
    path = "/api/v1/code/test",
    request_body = CodeTestRequest,
    responses((status = 200, body = CodeTestResult))
)]
pub async fn test_code_connections(
    State(state): State<AppState>,
    auth: AuthContext,
    body: Option<Json<CodeTestRequest>>,
) -> std::result::Result<Json<CodeTestResult>, ApiError> {
    if auth.user.role != UserRole::Admin {
        return Err(ApiError(ZhermexError::Forbidden(
            "admin role required to test global code integrations".to_string(),
        )));
    }

    let req = body.map(|Json(v)| v).unwrap_or_default();
    let mut global_cfg = state.config.read().await.clone();
    if let Some(mut t3) = req.t3_code {
        if t3.token == "***REDACTED***" {
            let same_url = t3.url.trim().trim_end_matches('/')
                == global_cfg
                    .integrations
                    .t3_code
                    .url
                    .trim()
                    .trim_end_matches('/');
            if !same_url {
                return Err(ApiError(ZhermexError::Validation(
                    "re-enter t3_code.token when changing t3_code.url".to_string(),
                )));
            }
            t3.token = global_cfg.integrations.t3_code.token.clone();
        }
        global_cfg.integrations.t3_code = t3;
    }
    if let Some(mut gh) = req.github {
        if gh.token == "***REDACTED***" {
            gh.token = global_cfg.integrations.github.token.clone();
        }
        global_cfg.integrations.github = gh;
    }

    if let Some((tracker, worker)) = state.code_overrides() {
        let (tracker_res, worker_res) =
            tokio::join!(tracker.test_connection(), worker.test_connection());
        let tracker_status =
            tracker_res.unwrap_or_else(|err| zhermex_core::TrackerConnectionStatus {
                ok: false,
                kind: tracker.kind().to_string(),
                identity: None,
                detail: None,
                error: Some(err.to_string()),
            });
        let worker_status = worker_res.unwrap_or_else(|err| zhermex_core::WorkerConnectionStatus {
            ok: false,
            kind: worker.kind().to_string(),
            identity: None,
            detail: None,
            error: Some(err.to_string()),
        });
        return Ok(Json(CodeTestResult {
            tracker: tracker_status,
            worker: worker_status,
        }));
    }

    let layout = state.home.profile(&auth.active_profile.slug)?;
    let profile_cfg = ProfileConfig::load_or_create(&layout.config_path())?;
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let secret_provider = build_secret_provider(&profile_cfg.tools.secrets, &store)
        .ok()
        .flatten();

    let result = probe_code_connections(&global_cfg, secret_provider.as_deref()).await;
    Ok(Json(result))
}

#[utoipa::path(
    post,
    path = "/api/v1/code/threads",
    request_body = CodeThreadLaunchRequest,
    responses(
        (status = 200, body = CodeThreadLaunchOutcome),
        (status = 400, body = ErrorBody)
    )
)]
pub async fn launch_code_thread(
    State(state): State<AppState>,
    auth: AuthContext,
    Json(req): Json<CodeThreadLaunchRequest>,
) -> std::result::Result<Json<CodeThreadLaunchOutcome>, ApiError> {
    let engine = build_server_code_engine(&state, &auth.active_profile.slug).await?;
    let outcome = engine
        .launch_thread(LaunchThreadOptions {
            repo: req.repo,
            title: req.title,
            prompt: req.prompt,
            tier: req.tier,
            base_ref: req.base_ref,
            skills: req.skills,
            dry_run: req.dry_run,
        })
        .await?;
    Ok(Json(outcome))
}

#[utoipa::path(
    get,
    path = "/api/v1/code/threads",
    params(
        ("repo" = Option<String>, Query, description = "Optional repository filter (owner/name)"),
        ("limit" = Option<usize>, Query, description = "Maximum entries to return (default 50, max 200)"),
        ("include_settled" = Option<bool>, Query, description = "Include settled threads hidden by default")
    ),
    responses(
        (status = 200, body = Vec<CodeThreadLaunch>),
        (status = 400, body = ErrorBody)
    )
)]
pub async fn list_code_threads(
    State(state): State<AppState>,
    auth: AuthContext,
    Query(query): Query<ListCodeThreadsQuery>,
) -> std::result::Result<Json<Vec<CodeThreadLaunch>>, ApiError> {
    let engine = build_server_code_engine(&state, &auth.active_profile.slug).await?;
    let repo_filter = query
        .repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let threads = engine
        .list_thread_launches(repo_filter, query.limit, query.include_settled)
        .await?;
    Ok(Json(threads))
}

#[utoipa::path(
    get,
    path = "/api/v1/code/skills",
    params(
        ("repo" = Option<String>, Query, description = "Optional repository (owner/name) to query project-scoped T3 skills"),
        ("tier" = Option<CodeTier>, Query, description = "Execution tier used to pick the active T3 provider (defaults to low)")
    ),
    responses(
        (status = 200, body = Vec<WorkerSkillInfo>)
    )
)]
pub async fn list_code_skills(
    State(state): State<AppState>,
    auth: AuthContext,
    Query(query): Query<ListCodeSkillsQuery>,
) -> std::result::Result<Json<Vec<WorkerSkillInfo>>, ApiError> {
    let Ok(engine) = build_server_code_engine(&state, &auth.active_profile.slug).await else {
        return Ok(Json(Vec::new()));
    };
    let repo_filter = query
        .repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let skills = engine.list_skills(repo_filter, query.tier).await;
    Ok(Json(skills))
}
