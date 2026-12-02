pub mod auth;
pub mod embed;
pub mod error;
pub mod routes;
pub mod state;

use axum::Router;
use tokio::net::TcpListener;
use tower_http::compression::CompressionLayer;
use tower_http::trace::TraceLayer;
use zhermex_core::{HomeLayout, Result, ZhermexError};

pub use state::AppState;

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .nest("/api/v1", routes::api_router())
        .fallback(embed::serve_embedded_spa)
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

pub async fn serve(home: HomeLayout, bind_override: Option<String>) -> Result<()> {
    let state = AppState::init(home)?;
    let bind = if let Some(addr) = bind_override {
        addr
    } else {
        state.config.read().await.server.bind.clone()
    };

    let app = build_router(state);
    let listener = TcpListener::bind(&bind)
        .await
        .map_err(|e| ZhermexError::Config(format!("failed to bind {bind}: {e}")))?;

    tracing::info!(addr = %bind, "zhermex server listening");
    axum::serve(listener, app)
        .await
        .map_err(|e| ZhermexError::Config(format!("server error: {e}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tempfile::tempdir;
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_setup_login_and_me_flow() {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        let state = AppState::init(home).unwrap();
        let app = build_router(state);

        // 1. Health
        let res = app
            .clone()
            .oneshot(Request::get("/api/v1/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        // 2. Status reports needs_setup=true
        let res = app
            .clone()
            .oneshot(
                Request::get("/api/v1/auth/status")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let status_json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(status_json["needs_setup"], true);

        // 3. Initial setup creates admin + default profile
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/auth/setup")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"username":"raphael","password":"password123"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
        let body_bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let setup_json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
        let token = setup_json["token"].as_str().unwrap().to_string();
        assert_eq!(setup_json["active_profile"]["slug"], "default");

        // 4. Second setup attempt rejected with 409
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/auth/setup")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"username":"other","password":"password123"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CONFLICT);

        // 5. Protected /auth/me works with Bearer token
        let res = app
            .clone()
            .oneshot(
                Request::get("/api/v1/auth/me")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        // 6. OpenAPI spec renders
        let res = app
            .oneshot(
                Request::get("/api/v1/openapi.json")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
    }
}
