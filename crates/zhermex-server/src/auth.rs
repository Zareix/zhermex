use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum_extra::extract::CookieJar;
use axum_extra::extract::cookie::{Cookie, SameSite};
use zhermex_core::ZhermexError;
use zhermex_storage::{AuthTokenRecord, ProfileRecord, UserRecord};

use crate::error::ApiError;
use crate::state::AppState;
use crate::telemetry::{RequestAuthInfo, RequestId};

pub const SESSION_COOKIE_NAME: &str = "zhermex_session";
pub const PROFILE_HEADER_NAME: &str = "x-zhermex-profile";

#[derive(Debug, Clone)]
pub struct AuthContext {
    pub user: UserRecord,
    pub session: AuthTokenRecord,
    pub raw_token: String,
    pub active_profile: ProfileRecord,
    pub request_id: Option<String>,
}

pub fn extract_raw_token(parts: &Parts, jar: &CookieJar) -> Option<String> {
    if let Some(auth_val) = parts.headers.get(AUTHORIZATION)
        && let Ok(auth_str) = auth_val.to_str()
        && let Some(token) = auth_str.strip_prefix("Bearer ")
        && !token.trim().is_empty()
    {
        return Some(token.trim().to_string());
    }

    jar.get(SESSION_COOKIE_NAME)
        .map(|c| c.value().to_string())
        .filter(|v| !v.is_empty())
}

impl FromRequestParts<AppState> for AuthContext {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let jar = CookieJar::from_headers(&parts.headers);
        let raw_token = extract_raw_token(parts, &jar).ok_or_else(|| {
            ApiError(ZhermexError::Unauthorized(
                "authentication required".to_string(),
            ))
        })?;

        let (user, session) = state
            .global_store
            .validate_auth_session(&raw_token)?
            .ok_or_else(|| {
                ApiError(ZhermexError::Unauthorized(
                    "invalid or expired session token".to_string(),
                ))
            })?;

        let query_profile = parts.uri.query().and_then(|q| {
            q.split('&').find_map(|pair| {
                let (k, v) = pair.split_once('=')?;
                if k == "profile" && !v.trim().is_empty() {
                    Some(v.trim().to_string())
                } else {
                    None
                }
            })
        });

        let requested_profile = parts
            .headers
            .get(PROFILE_HEADER_NAME)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(ToString::to_string)
            .or(query_profile)
            .unwrap_or_else(|| user.default_profile_id.clone());

        let active_profile = state
            .global_store
            .get_profile_for_user(&user.id, &requested_profile)?
            .ok_or_else(|| {
                ApiError(ZhermexError::Forbidden(format!(
                    "profile '{requested_profile}' not found or not owned by user"
                )))
            })?;

        let request_id = parts.extensions.get::<RequestId>().map(|r| r.0.clone());
        if let Some(auth_info) = parts.extensions.get::<RequestAuthInfo>() {
            auth_info.record(&user.id, &active_profile.slug);
        }

        let current_span = tracing::Span::current();
        current_span.record("user_id", tracing::field::display(&user.id));
        current_span.record("profile", tracing::field::display(&active_profile.slug));

        Ok(Self {
            user,
            session,
            raw_token,
            active_profile,
            request_id,
        })
    }
}

pub fn build_session_cookie(token: String, secure: bool, ttl_days: i64) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE_NAME, token))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .max_age(time::Duration::days(ttl_days))
        .build()
}

pub fn clear_session_cookie(secure: bool) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE_NAME, ""))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .max_age(time::Duration::seconds(0))
        .build()
}
