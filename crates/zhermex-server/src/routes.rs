use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};
use zhermex_core::ZhermexError;
use zhermex_storage::{AuthTokenRecord, ProfileRecord, SessionRecord, UserRecord, UserRole};

use crate::auth::{AuthContext, SESSION_COOKIE_NAME, build_session_cookie, clear_session_cookie};
use crate::error::{ApiError, ErrorBody};
use crate::state::AppState;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Zhermex API",
        version = "0.1.0",
        description = "Lightweight autonomous personal AI agent API"
    ),
    paths(
        health,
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
        list_sessions,
        create_session,
    ),
    components(schemas(
        ErrorBody,
        HealthResponse,
        AuthStatusResponse,
        SetupRequest,
        LoginRequest,
        AuthSuccessResponse,
        MeResponse,
        CreateTokenRequest,
        CreatedTokenResponse,
        CreateProfileRequest,
        CreateSessionRequest,
        UserRecord,
        UserRole,
        ProfileRecord,
        AuthTokenRecord,
        SessionRecord,
    ))
)]
pub struct ApiDoc;

pub fn api_router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/openapi.json", get(openapi_json))
        .route("/auth/status", get(auth_status))
        .route("/auth/setup", post(auth_setup))
        .route("/auth/login", post(auth_login))
        .route("/auth/logout", post(auth_logout))
        .route("/auth/me", get(auth_me))
        .route("/auth/tokens", get(list_tokens).post(create_token))
        .route("/auth/tokens/{id}", delete(revoke_token))
        .route("/profiles", get(list_profiles).post(create_profile))
        .route("/sessions", get(list_sessions).post(create_session))
}

async fn openapi_json() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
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
        let active_profile = state
            .global_store
            .get_profile_for_user(&user.id, &user.default_profile_id)?;
        return Ok(Json(AuthStatusResponse {
            needs_setup: false,
            authenticated: true,
            user: Some(user),
            active_profile,
        }));
    }

    Ok(Json(AuthStatusResponse {
        needs_setup: false,
        authenticated: false,
        user: None,
        active_profile: None,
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
    jar: CookieJar,
    Json(req): Json<SetupRequest>,
) -> Result<(StatusCode, CookieJar, Json<AuthSuccessResponse>), ApiError> {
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

    let (user, profile) = state.global_store.create_user_with_default_profile(
        &req.username,
        &req.password,
        UserRole::Admin,
        slug,
        display_name,
    )?;

    state.profile_store(&profile.slug).await?;

    let (cookie_secure, ttl_days) = {
        let cfg = state.config.read().await;
        (cfg.server.cookie_secure, cfg.server.session_ttl_days)
    };
    let (_session, raw_token) =
        state
            .global_store
            .create_auth_session(&user.id, "web-setup", Some(ttl_days))?;

    let jar = jar.add(build_session_cookie(
        raw_token.clone(),
        cookie_secure,
        ttl_days,
    ));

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
    jar: CookieJar,
    Json(req): Json<LoginRequest>,
) -> Result<(CookieJar, Json<AuthSuccessResponse>), ApiError> {
    let user = state
        .global_store
        .authenticate(&req.username, &req.password)?;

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
    let (_session, raw_token) =
        state
            .global_store
            .create_auth_session(&user.id, label, Some(ttl_days))?;

    let jar = jar.add(build_session_cookie(
        raw_token.clone(),
        cookie_secure,
        ttl_days,
    ));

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
    state
        .global_store
        .revoke_auth_session_by_token(&auth.raw_token)?;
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
    Ok(Json(MeResponse {
        user: auth.user,
        active_profile: auth.active_profile,
        profiles,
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
    let label = req.label.trim();
    if label.is_empty() {
        return Err(ApiError(ZhermexError::Validation(
            "token label is required".to_string(),
        )));
    }

    let (record, token) =
        state
            .global_store
            .create_auth_session(&auth.user.id, label, req.ttl_days)?;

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
    let revoked = state
        .global_store
        .revoke_auth_session_by_id(&auth.user.id, &id)?;
    if !revoked {
        return Err(ApiError(ZhermexError::NotFound(
            "token not found".to_string(),
        )));
    }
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
    let display_name = req.display_name.trim();
    if display_name.is_empty() {
        return Err(ApiError(ZhermexError::Validation(
            "display_name is required".to_string(),
        )));
    }

    let profile =
        state
            .global_store
            .create_profile(&auth.user.id, req.slug.trim(), display_name)?;
    state.profile_store(&profile.slug).await?;

    Ok((StatusCode::CREATED, Json(profile)))
}

#[derive(Debug, Deserialize)]
pub struct ListSessionsQuery {
    pub limit: Option<i64>,
}

#[utoipa::path(
    get,
    path = "/api/v1/sessions",
    params(("limit" = Option<i64>, Query, description = "Max sessions to return (default 20)")),
    responses((status = 200, body = Vec<SessionRecord>))
)]
async fn list_sessions(
    State(state): State<AppState>,
    auth: AuthContext,
    Query(query): Query<ListSessionsQuery>,
) -> Result<Json<Vec<SessionRecord>>, ApiError> {
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let sessions = store.list_sessions(limit)?;
    Ok(Json(sessions))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateSessionRequest {
    #[serde(default)]
    pub title: Option<String>,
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
    let title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("New chat");
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let session = store.create_session(title, "chat")?;
    Ok((StatusCode::CREATED, Json(session)))
}
