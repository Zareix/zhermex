use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use utoipa::ToSchema;
use zhermex_core::ZhermexError;

#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorBody {
    pub error: String,
}

#[derive(Debug)]
pub struct ApiError(pub ZhermexError);

impl From<ZhermexError> for ApiError {
    fn from(value: ZhermexError) -> Self {
        Self(value)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = match self.0 {
            ZhermexError::Validation(msg) | ZhermexError::Config(msg) => {
                (StatusCode::BAD_REQUEST, msg)
            }
            ZhermexError::Unauthorized(msg) => (StatusCode::UNAUTHORIZED, msg),
            ZhermexError::Forbidden(msg) => (StatusCode::FORBIDDEN, msg),
            ZhermexError::NotFound(msg) => (StatusCode::NOT_FOUND, msg),
            ZhermexError::Conflict(msg) => (StatusCode::CONFLICT, msg),
            other => {
                tracing::error!(error = %other, "internal server error");
                (StatusCode::INTERNAL_SERVER_ERROR, other.to_string())
            }
        };

        (status, Json(ErrorBody { error: message })).into_response()
    }
}
