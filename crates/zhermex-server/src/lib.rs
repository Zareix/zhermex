pub mod attachments;
pub mod auth;
pub mod code;
pub mod crons;
pub mod embed;
pub mod error;
pub mod revisions;
pub mod routes;
pub mod runs;
mod skill_reflection;
pub mod state;
pub mod telemetry;

use axum::{Router, middleware};
pub use state::AppState;
use tokio::net::TcpListener;
use tower_http::compression::CompressionLayer;
use utoipa::OpenApi as _;
use zhermex_core::{HomeLayout, Result, ZhermexError};

/// Render the OpenAPI 3.1 specification as pretty-printed JSON.
pub fn openapi_json_pretty() -> Result<String> {
    routes::ApiDoc::openapi()
        .to_pretty_json()
        .map_err(|e| ZhermexError::Config(format!("failed to serialize OpenAPI spec: {e}")))
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .nest("/api/v1", routes::api_router())
        .fallback(embed::serve_embedded_spa)
        .layer(CompressionLayer::new())
        .layer(middleware::from_fn(
            telemetry::request_correlation_middleware,
        ))
        .with_state(state)
}

pub async fn serve(home: HomeLayout, bind_override: Option<String>) -> Result<()> {
    serve_with_memory_reclaim(home, bind_override, None).await
}

pub async fn serve_with_memory_reclaim(
    home: HomeLayout,
    bind_override: Option<String>,
    memory_reclaim: Option<fn()>,
) -> Result<()> {
    let mut state = AppState::init(home)?;
    if let Some(reclaim) = memory_reclaim {
        state = state.with_memory_reclaim(reclaim);
    }
    #[cfg(debug_assertions)]
    seed_dev_admin(&state)?;
    state.cron_engine.spawn_scheduler(state.clone());

    let bind = if let Some(addr) = bind_override {
        addr
    } else {
        state.config.read().await.server.bind.clone()
    };

    let app = build_router(state.clone());
    let listener = TcpListener::bind(&bind)
        .await
        .map_err(|e| ZhermexError::Config(format!("failed to bind {bind}: {e}")))?;

    tracing::info!(addr = %bind, "zhermex server listening");

    // Background maintenance: reaps idle MCP clients, prunes idle SSE
    // channels, expired auth sessions, orphan uploads and checkpoints WALs.
    let maintenance_state = state.clone();
    let maintenance = tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(5 * 60));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            maintenance_state.run_maintenance_pass().await;
        }
    });

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .map_err(|e| ZhermexError::Config(format!("server error: {e}")))?;

    maintenance.abort();
    // Terminate stdio MCP child processes cleanly on container stop/restart.
    state.mcp_manager.shutdown_all().await;
    Ok(())
}

/// Resolves when SIGINT (`ctrl_c`) or SIGTERM (Unix) is received.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {},
            _ = term.recv() => {},
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// Debug builds only: a known `admin` / `password` login is enabled when
/// `ZHERMEX_DEV_LOGIN=1` is set explicitly, so a debug build is never open by
/// default.
#[cfg(debug_assertions)]
pub(crate) fn dev_login_enabled() -> bool {
    std::env::var("ZHERMEX_DEV_LOGIN").is_ok_and(|v| v == "1")
}

/// Debug builds used for local development get a known `admin` / `password`
/// account so the mobile simulator can sign in without a setup step.
#[cfg(debug_assertions)]
fn seed_dev_admin(state: &AppState) -> Result<()> {
    if !dev_login_enabled() {
        return Ok(());
    }
    if state.global_store.get_user_by_username("admin")?.is_some() {
        return Ok(());
    }
    state.global_store.create_user_with_default_profile(
        "admin",
        "password",
        zhermex_storage::UserRole::Admin,
        "admin",
        "Admin",
    )?;
    tracing::warn!("dev mode: seeded default admin/password login");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use async_trait::async_trait;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tempfile::tempdir;
    use tower::ServiceExt;
    use zhermex_core::traits::{ChatRequest, LlmEvent, LlmEventStream, LlmProvider, TokenUsage};

    struct MockStreamingProvider;

    #[async_trait]
    impl LlmProvider for MockStreamingProvider {
        async fn stream_chat(&self, req: ChatRequest) -> Result<LlmEventStream> {
            let is_title_gen = req.tools.is_empty()
                && req.messages.first().is_some_and(|m| {
                    m.parts.iter().any(|p| match p {
                        zhermex_core::traits::ContentPart::Text { text } => {
                            text.contains("thread titles")
                        }
                        _ => false,
                    })
                });
            if is_title_gen {
                let events = vec![
                    Ok(LlmEvent::TextDelta {
                        delta: "Greeting Zhermex".to_string(),
                    }),
                    Ok(LlmEvent::Done {
                        finish_reason: Some("stop".to_string()),
                    }),
                ];
                return Ok(Box::pin(futures::stream::iter(events)));
            }

            let events = vec![
                Ok(LlmEvent::ThinkingDelta {
                    delta: "Planning answer...".to_string(),
                }),
                Ok(LlmEvent::TextDelta {
                    delta: "Hello ".to_string(),
                }),
                Ok(LlmEvent::TextDelta {
                    delta: "from Zhermex!".to_string(),
                }),
                Ok(LlmEvent::Usage(TokenUsage {
                    prompt_tokens: 10,
                    completion_tokens: 5,
                    total_tokens: 15,
                    ..Default::default()
                })),
                Ok(LlmEvent::Done {
                    finish_reason: Some("stop".to_string()),
                }),
            ];
            Ok(Box::pin(futures::stream::iter(events)))
        }
    }

    #[tokio::test]
    async fn dev_admin_password_login_works_in_debug_builds() {
        // The dev login is opt-in only; enable it for this test.
        // SAFETY: test-local env mutation, read synchronously by the login handler.
        unsafe { std::env::set_var("ZHERMEX_DEV_LOGIN", "1") };
        // Fresh local home: serve() seeds admin/password.
        let dir = tempdir().unwrap();
        let state = AppState::init(HomeLayout::from_root(dir.path())).unwrap();
        seed_dev_admin(&state).unwrap();
        let app = build_router(state);
        let login = |app: Router| {
            app.oneshot(
                Request::post("/api/v1/auth/login")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"username":"admin","password":"password"}"#))
                    .unwrap(),
            )
        };
        let res = login(app).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        // Existing local admin with another password: the dev fallback still accepts it.
        let dir = tempdir().unwrap();
        let state = AppState::init(HomeLayout::from_root(dir.path())).unwrap();
        state
            .global_store
            .create_user_with_default_profile(
                "admin",
                "another-password",
                zhermex_storage::UserRole::Admin,
                "default",
                "Default",
            )
            .unwrap();
        let app = build_router(state);
        let res = login(app).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
    }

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

    #[tokio::test]
    async fn detached_run_persists_events_and_commits_assistant_message() {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        let state = AppState::init(home)
            .unwrap()
            .with_provider_override(Arc::new(MockStreamingProvider));
        let app = build_router(state.clone());

        // Setup user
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
        let setup_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let token = setup_json["token"].as_str().unwrap().to_string();

        // Create session
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/sessions")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
        let session_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let session_id = session_json["id"].as_str().unwrap().to_string();

        // Send user message without opening SSE stream (simulates disconnected client!)
        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{session_id}/messages"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"content":"Say hello to Zhermex"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);

        // Wait briefly for background run to finish
        for _ in 0..40 {
            if !state
                .run_manager
                .is_session_running("default", &session_id)
                .await
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }

        // Fetch session detail -> auto-titled + assistant message persisted + events replayable
        let res = app
            .clone()
            .oneshot(
                Request::get(format!("/api/v1/sessions/{session_id}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let detail: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();

        let title = detail["session"]["title"].as_str().unwrap();
        assert!(
            title == "Say hello to Zhermex" || title == "Greeting Zhermex",
            "unexpected title: {title}"
        );
        let messages = detail["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1]["role"], "assistant");
        assert!(detail["latest_seq"].as_i64().unwrap() >= 4);

        // Verify persisted event replay works from seq=0
        let store = state.profile_store("default").await.unwrap();
        let replayed = store.list_events_after(&session_id, 0).unwrap();
        assert!(
            replayed
                .iter()
                .any(|e| matches!(e.kind, zhermex_core::RunEventKind::RunCompleted { .. }))
        );

        // Turn duration: authoritative on the terminal event, persisted on `runs`,
        // and exposed in the session detail so a reloaded client can render it.
        let event_duration = replayed
            .iter()
            .find_map(|e| match e.kind {
                zhermex_core::RunEventKind::RunCompleted { duration_ms, .. } => duration_ms,
                _ => None,
            })
            .expect("run_completed carries duration_ms");
        let runs = detail["runs"].as_array().unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0]["status"], "completed");
        assert_eq!(runs[0]["id"], messages[1]["run_id"]);
        assert_eq!(runs[0]["duration_ms"].as_u64(), Some(event_duration));
        assert!(detail["active_run"].is_null());

        // Reconnect scenario: a client resuming with `after_seq` past `run_started`
        // still receives the terminal event with the same duration.
        let run_started_seq = replayed
            .iter()
            .find(|e| matches!(e.kind, zhermex_core::RunEventKind::RunStarted { .. }))
            .map(|e| e.seq)
            .unwrap();
        let resumed = store
            .list_events_after(&session_id, run_started_seq)
            .unwrap();
        let resumed_duration = resumed.iter().find_map(|e| match e.kind {
            zhermex_core::RunEventKind::RunCompleted { duration_ms, .. } => duration_ms,
            _ => None,
        });
        assert_eq!(resumed_duration, Some(event_duration));
    }

    struct MockToolCallingProvider {
        calls: std::sync::atomic::AtomicUsize,
    }

    #[async_trait]
    impl LlmProvider for MockToolCallingProvider {
        async fn stream_chat(&self, req: ChatRequest) -> Result<LlmEventStream> {
            // Ignore background parallel title generation calls so tool turns remain deterministic.
            if req.tools.is_empty() {
                let events = vec![
                    Ok(LlmEvent::TextDelta {
                        delta: "Write Hello File".to_string(),
                    }),
                    Ok(LlmEvent::Done {
                        finish_reason: Some("stop".to_string()),
                    }),
                ];
                return Ok(Box::pin(futures::stream::iter(events)));
            }

            let turn = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if turn == 0 {
                // Verify builtin tools were exposed to the LLM
                assert!(req.tools.iter().any(|t| t.name == "write_file"));
                assert!(req.tools.iter().any(|t| t.name == "terminal"));
                assert!(req.tools.iter().any(|t| t.name == "memory_write"));
                assert!(req.tools.iter().any(|t| t.name == "session_manage"));
                let events = vec![
                    Ok(LlmEvent::ToolCallDelta {
                        index: 0,
                        id: Some("call_write_1".to_string()),
                        name: Some("write_file".to_string()),
                        arguments_delta: r#"{"path":"hello.txt","content":"hi tools"}"#.to_string(),
                    }),
                    Ok(LlmEvent::Done {
                        finish_reason: Some("tool_calls".to_string()),
                    }),
                ];
                Ok(Box::pin(futures::stream::iter(events)))
            } else {
                let events = vec![
                    Ok(LlmEvent::TextDelta {
                        delta: "File hello.txt written.".to_string(),
                    }),
                    Ok(LlmEvent::Done {
                        finish_reason: Some("stop".to_string()),
                    }),
                ];
                Ok(Box::pin(futures::stream::iter(events)))
            }
        }
    }

    #[tokio::test]
    async fn multi_turn_tool_calling_loop_executes_tools_and_persists_results() {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        let state = AppState::init(home.clone())
            .unwrap()
            .with_provider_override(Arc::new(MockToolCallingProvider {
                calls: std::sync::atomic::AtomicUsize::new(0),
            }));
        let app = build_router(state.clone());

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
        let setup_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let token = setup_json["token"].as_str().unwrap().to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/sessions")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let session_id = serde_json::from_slice::<serde_json::Value>(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{session_id}/messages"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"content":"Write hello.txt"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);

        for _ in 0..40 {
            if !state
                .run_manager
                .is_session_running("default", &session_id)
                .await
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }

        let written = std::fs::read_to_string(
            home.profile("default")
                .unwrap()
                .workspace_dir()
                .join("hello.txt"),
        )
        .unwrap();
        assert_eq!(written, "hi tools");

        let store = state.profile_store("default").await.unwrap();
        let messages = store.list_messages(&session_id).unwrap();
        // user -> assistant(tool_call) -> tool(tool_result) -> assistant(final text)
        assert_eq!(messages.len(), 4);
        let events = store.list_events_after(&session_id, 0).unwrap();
        assert!(
            events
                .iter()
                .any(|e| matches!(e.kind, zhermex_core::RunEventKind::ToolStarted { .. }))
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e.kind, zhermex_core::RunEventKind::ToolFinished { .. }))
        );
    }

    struct MockAlwaysToolCallsProvider {
        calls: std::sync::atomic::AtomicUsize,
    }

    #[async_trait]
    impl LlmProvider for MockAlwaysToolCallsProvider {
        async fn stream_chat(&self, req: ChatRequest) -> Result<LlmEventStream> {
            // Ignore background parallel title generation calls so tool turns remain deterministic.
            if req.tools.is_empty() {
                let events = vec![
                    Ok(LlmEvent::TextDelta {
                        delta: "Title".to_string(),
                    }),
                    Ok(LlmEvent::Done {
                        finish_reason: Some("stop".to_string()),
                    }),
                ];
                return Ok(Box::pin(futures::stream::iter(events)));
            }
            let n = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let events = vec![
                Ok(LlmEvent::ToolCallDelta {
                    index: 0,
                    id: Some(format!("call_{n}")),
                    name: Some("write_file".to_string()),
                    arguments_delta: format!(r#"{{"path":"f{n}.txt","content":"x"}}"#),
                }),
                Ok(LlmEvent::Done {
                    finish_reason: Some("tool_calls".to_string()),
                }),
            ];
            Ok(Box::pin(futures::stream::iter(events)))
        }
    }

    #[tokio::test]
    async fn tool_iteration_limit_from_profile_config_stops_run() {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        let state = AppState::init(home.clone())
            .unwrap()
            .with_provider_override(Arc::new(MockAlwaysToolCallsProvider {
                calls: std::sync::atomic::AtomicUsize::new(0),
            }));
        std::fs::create_dir_all(home.profile("default").unwrap().root()).unwrap();
        std::fs::write(
            home.profile("default").unwrap().config_path(),
            "tools:\n  max_tool_iterations: 2\n",
        )
        .unwrap();
        let app = build_router(state.clone());

        // Setup + session + message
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
        let setup_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let token = setup_json["token"].as_str().unwrap().to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/sessions")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let session_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let session_id = session_json["id"].as_str().unwrap().to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{session_id}/messages"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"content":"loop forever"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);

        for _ in 0..200 {
            if !state
                .run_manager
                .is_session_running("default", &session_id)
                .await
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }

        let store = state.profile_store("default").await.unwrap();
        let runs = store.list_runs_for_session(&session_id).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].status, "failed");
        let error = runs[0].error.as_deref().unwrap();
        assert!(
            error.contains("Tool iteration limit reached (2)"),
            "unexpected error: {error}"
        );

        // Exactly 2 tool iterations executed before the cap stopped the run.
        let workspace = home.profile("default").unwrap().workspace_dir();
        assert!(workspace.join("f0.txt").exists());
        assert!(workspace.join("f1.txt").exists());
        assert!(!workspace.join("f2.txt").exists());
    }

    #[tokio::test]
    async fn crons_script_preflight_prompt_and_mcp_endpoints_work() {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        let state = AppState::init(home)
            .unwrap()
            .with_provider_override(Arc::new(MockStreamingProvider));
        let app = build_router(state.clone());

        // Setup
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
        let token = serde_json::from_slice::<serde_json::Value>(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap()["token"]
            .as_str()
            .unwrap()
            .to_string();

        // 1. Create & run a 0-token script cron
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/crons")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{
                            "name": "Echo check",
                            "schedule": "0 * * * *",
                            "timezone": "Europe/Paris",
                            "payload": { "kind": "script", "command": "echo script-ok" },
                            "notify_policy": "never"
                        }"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
        let created_cron: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(created_cron["notify_group"].is_null());
        let script_cron_id = created_cron["id"].as_str().unwrap().to_string();

        // PATCH notify_group: set -> keep when omitted -> clear with explicit null
        let res = app
            .clone()
            .oneshot(
                Request::patch(format!("/api/v1/crons/{script_cron_id}"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"notify_group": "Deals"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let patched: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(patched["notify_group"], "Deals");

        let res = app
            .clone()
            .oneshot(
                Request::patch(format!("/api/v1/crons/{script_cron_id}"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"name": "Echo check renamed"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let patched: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(patched["notify_group"], "Deals");

        let res = app
            .clone()
            .oneshot(
                Request::patch(format!("/api/v1/crons/{script_cron_id}"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"notify_group": null}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let patched: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(patched["notify_group"].is_null());

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/crons/{script_cron_id}/run"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);

        for _ in 0..40 {
            if !state
                .cron_engine
                .is_running("default", &script_cron_id)
                .await
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }

        let res = app
            .clone()
            .oneshot(
                Request::get(format!("/api/v1/crons/{script_cron_id}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let detail: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(detail["runs"][0]["status"], "completed");
        assert_eq!(detail["runs"][0]["exit_code"], 0);
        assert!(
            detail["runs"][0]["output_excerpt"]
                .as_str()
                .unwrap()
                .contains("script-ok")
        );

        // 2. Prompt cron with failing preflight -> skipped (0 LLM tokens!)
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/crons")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{
                            "name": "Preflight gated",
                            "schedule": "*/15 * * * *",
                            "timezone": "UTC",
                            "payload": {
                                "kind": "prompt",
                                "prompt": "Should not run",
                                "preflight": "echo nothing-new && exit 1"
                            },
                            "notify_policy": "never"
                        }"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
        let gated_id = serde_json::from_slice::<serde_json::Value>(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        let _ = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/crons/{gated_id}/run"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        for _ in 0..40 {
            if !state.cron_engine.is_running("default", &gated_id).await {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }

        let res = app
            .clone()
            .oneshot(
                Request::get(format!("/api/v1/crons/{gated_id}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let gated_detail: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(gated_detail["runs"][0]["status"], "skipped");
        assert!(gated_detail["runs"][0]["session_id"].is_null());

        // 3. MCP status + reload endpoints
        let res = app
            .clone()
            .oneshot(
                Request::get("/api/v1/mcp")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let res = app
            .oneshot(
                Request::post("/api/v1/mcp/reload")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn auto_compaction_summarizes_old_messages_and_preserves_history() {
        use std::sync::Mutex;
        use zhermex_core::traits::{ContentPart, MessageRole};

        struct CapturingProvider {
            seen_requests: Arc<Mutex<Vec<ChatRequest>>>,
        }

        #[async_trait]
        impl LlmProvider for CapturingProvider {
            async fn stream_chat(&self, req: ChatRequest) -> Result<LlmEventStream> {
                let is_compactor = req.messages.first().is_some_and(|m| {
                    m.parts.iter().any(|p| match p {
                        ContentPart::Text { text } => text.contains("conversation compactor"),
                        _ => false,
                    })
                });
                self.seen_requests.lock().unwrap().push(req);

                let text = if is_compactor {
                    "## Summary\n- User wants a Rust agent named Zhermex.".to_string()
                } else {
                    "Got it, continuing from the compacted context!".to_string()
                };

                let events = vec![
                    Ok(LlmEvent::TextDelta { delta: text }),
                    Ok(LlmEvent::Done {
                        finish_reason: Some("stop".to_string()),
                    }),
                ];
                Ok(Box::pin(futures::stream::iter(events)))
            }
        }

        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let state = AppState::init(home.clone())
            .unwrap()
            .with_provider_override(Arc::new(CapturingProvider {
                seen_requests: seen.clone(),
            }));
        let app = build_router(state.clone());

        // Setup user + default profile
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/auth/setup")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({
                            "username": "admin",
                            "password": "password123"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
        let setup_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let token = setup_json["token"].as_str().unwrap().to_string();

        // Set a low compaction threshold so auto-compaction triggers deterministically
        let layout = home.profile("default").unwrap();
        let mut pcfg =
            zhermex_core::config::ProfileConfig::load_or_create(&layout.config_path()).unwrap();
        pcfg.context.compaction_threshold_tokens = Some(250);
        pcfg.save(&layout.config_path(), None).unwrap();

        // Seed a session with 10 messages (older turns + recent tail)
        let store = state.profile_store("default").await.unwrap();
        let session = store.create_session("Long chat", "chat").unwrap();
        for i in 0..5 {
            store
                .insert_message(
                    &session.id,
                    None,
                    MessageRole::User,
                    &[ContentPart::Text {
                        text: format!("User turn {i}: {}", "alpha beta gamma ".repeat(15)),
                    }],
                    None,
                )
                .unwrap();
            store
                .insert_message(
                    &session.id,
                    None,
                    MessageRole::Assistant,
                    &[ContentPart::Text {
                        text: format!("Assistant turn {i}: {}", "delta epsilon zeta ".repeat(15)),
                    }],
                    None,
                )
                .unwrap();
        }

        // Send a new message -> triggers auto-compaction before the LLM turn
        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{}/messages", session.id))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({ "content": "Now summarize where we are." }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);

        for _ in 0..80 {
            if !state
                .run_manager
                .is_session_running("default", &session.id)
                .await
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }

        // Verify persisted summary + summary_through_message_id + all 12 messages preserved
        let updated = store.get_session(&session.id).unwrap().unwrap();
        assert!(
            updated
                .summary
                .as_deref()
                .unwrap_or("")
                .contains("Rust agent named Zhermex")
        );
        assert!(updated.summary_through_message_id.is_some());
        assert_eq!(store.list_messages(&session.id).unwrap().len(), 12);

        // Verify ContextCompacted event and compaction checkpoint were persisted
        let events = store.list_events_after(&session.id, 0).unwrap();
        assert!(
            events
                .iter()
                .any(|e| e.kind.event_type() == "context_compacted")
        );
        let compactions = store.list_session_compactions(&session.id).unwrap();
        assert_eq!(compactions.len(), 1);
        assert_eq!(compactions[0].mode, "auto");
        assert_eq!(compactions[0].compacted_messages, 5);
        assert_eq!(
            Some(compactions[0].through_message_id.as_str()),
            updated.summary_through_message_id.as_deref()
        );
        // Checkpoint is anchored right after the user message that triggered compaction (msg #11, before msg #12 assistant reply).
        let all_msgs = store.list_messages(&session.id).unwrap();
        assert_eq!(compactions[0].after_message_id, all_msgs[10].id);

        // Verify GET /api/v1/sessions/{id} exposes the checkpoint
        let detail_res = app
            .clone()
            .oneshot(
                Request::get(format!("/api/v1/sessions/{}", session.id))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(detail_res.status(), StatusCode::OK);
        let detail_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(detail_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(detail_json["compactions"].as_array().unwrap().len(), 1);
        assert_eq!(
            detail_json["compactions"][0]["after_message_id"].as_str(),
            Some(all_msgs[10].id.as_str())
        );

        // Verify the final LLM call received `<conversation_summary>` and trimmed history
        let reqs = seen.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        // Both compaction and main turn must propagate session_id (required by e.g. OpenCode Go).
        assert_eq!(reqs[0].session_id.as_deref(), Some(session.id.as_str()));
        assert_eq!(reqs[1].session_id.as_deref(), Some(session.id.as_str()));
        let final_sys = reqs[1]
            .messages
            .iter()
            .filter(|m| matches!(m.role, zhermex_core::traits::MessageRole::System))
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| match p {
                ContentPart::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(final_sys.contains("<conversation_summary>"));
        assert!(final_sys.contains("Rust agent named Zhermex"));
        // 2 system messages (stable prefix + mutable context) + 6 recent kept
        // messages (11 active - 5 compacted).
        assert_eq!(reqs[1].messages.len(), 8);
    }

    #[tokio::test]
    async fn auto_compaction_triggers_from_provider_prompt_tokens_and_does_not_loop() {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use zhermex_core::traits::{ContentPart, MessageRole, TokenUsage};

        struct UsageAwareProvider {
            compactor_calls: Arc<AtomicUsize>,
            seen_requests: Arc<Mutex<Vec<ChatRequest>>>,
        }

        #[async_trait]
        impl LlmProvider for UsageAwareProvider {
            async fn stream_chat(&self, req: ChatRequest) -> Result<LlmEventStream> {
                let is_compactor = req.messages.first().is_some_and(|m| {
                    m.parts.iter().any(|p| match p {
                        ContentPart::Text { text } => text.contains("conversation compactor"),
                        _ => false,
                    })
                });
                self.seen_requests.lock().unwrap().push(req);

                if is_compactor {
                    self.compactor_calls.fetch_add(1, Ordering::SeqCst);
                    return Ok(Box::pin(futures::stream::iter(vec![
                        Ok(LlmEvent::TextDelta {
                            delta: "## Summary\n- Compacted from real usage.".to_string(),
                        }),
                        Ok(LlmEvent::Done {
                            finish_reason: Some("stop".to_string()),
                        }),
                    ])));
                }

                // Post-compaction turn reports a small real prompt_tokens count.
                Ok(Box::pin(futures::stream::iter(vec![
                    Ok(LlmEvent::TextDelta {
                        delta: "Post-compaction reply.".to_string(),
                    }),
                    Ok(LlmEvent::Usage(TokenUsage {
                        prompt_tokens: 1_200,
                        completion_tokens: 20,
                        total_tokens: 1_220,
                        ..Default::default()
                    })),
                    Ok(LlmEvent::Done {
                        finish_reason: Some("stop".to_string()),
                    }),
                ])))
            }
        }

        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        let compactor_calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let state = AppState::init(home.clone())
            .unwrap()
            .with_provider_override(Arc::new(UsageAwareProvider {
                compactor_calls: compactor_calls.clone(),
                seen_requests: seen.clone(),
            }));
        let app = build_router(state.clone());

        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/auth/setup")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({ "username": "admin", "password": "password123" })
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let setup_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let token = setup_json["token"].as_str().unwrap().to_string();

        // Threshold 50k: raw text is tiny (~100 tokens), only real provider usage crosses it.
        let layout = home.profile("default").unwrap();
        let mut pcfg =
            zhermex_core::config::ProfileConfig::load_or_create(&layout.config_path()).unwrap();
        pcfg.context.compaction_threshold_tokens = Some(50_000);
        pcfg.save(&layout.config_path(), None).unwrap();

        let store = state.profile_store("default").await.unwrap();
        let session = store.create_session("Usage chat", "chat").unwrap();
        for i in 0..4 {
            store
                .insert_message(
                    &session.id,
                    None,
                    MessageRole::User,
                    &[ContentPart::Text {
                        text: format!("Short user msg {i}"),
                    }],
                    None,
                )
                .unwrap();
            let usage = (i == 3).then_some(TokenUsage {
                prompt_tokens: 55_000,
                completion_tokens: 30,
                total_tokens: 55_030,
                ..Default::default()
            });
            store
                .insert_message(
                    &session.id,
                    None,
                    MessageRole::Assistant,
                    &[ContentPart::Text {
                        text: format!("Short assistant msg {i}"),
                    }],
                    usage.as_ref(),
                )
                .unwrap();
        }

        // First send -> crosses 50k via last assistant's real prompt_tokens (55k) -> compacts once.
        let send = |body: &str| {
            app.clone().oneshot(
                Request::post(format!("/api/v1/sessions/{}/messages", session.id))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({ "content": body }).to_string(),
                    ))
                    .unwrap(),
            )
        };
        assert_eq!(
            send("Trigger compaction").await.unwrap().status(),
            StatusCode::ACCEPTED
        );
        for _ in 0..80 {
            if !state
                .run_manager
                .is_session_running("default", &session.id)
                .await
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        assert_eq!(compactor_calls.load(Ordering::SeqCst), 1);

        // Second send -> post-compaction assistant reported 1_200 prompt_tokens, must NOT re-compact.
        assert_eq!(
            send("Follow-up after compact").await.unwrap().status(),
            StatusCode::ACCEPTED
        );
        for _ in 0..80 {
            if !state
                .run_manager
                .is_session_running("default", &session.id)
                .await
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        assert_eq!(
            compactor_calls.load(Ordering::SeqCst),
            1,
            "must not re-trigger compaction using pre-compaction kept message usage"
        );
    }

    #[tokio::test]
    async fn parallel_auto_rename_does_not_block_run_and_respects_manual_rename() {
        use std::time::{Duration, Instant};
        use zhermex_core::traits::ContentPart;

        struct SlowTitleProvider;

        #[async_trait]
        impl LlmProvider for SlowTitleProvider {
            async fn stream_chat(&self, req: ChatRequest) -> Result<LlmEventStream> {
                let is_title_gen = req.tools.is_empty()
                    && req.messages.first().is_some_and(|m| {
                        m.parts.iter().any(|p| match p {
                            ContentPart::Text { text } => text.contains("thread titles"),
                            _ => false,
                        })
                    });

                if is_title_gen {
                    // Reasoning models burn any max_tokens budget before emitting text.
                    assert!(req.max_tokens.is_none());
                    // Session ID must be propagated so providers like OpenCode Go accept the request.
                    assert!(req.session_id.as_deref().is_some_and(|s| !s.is_empty()));
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    let events = vec![
                        Ok(LlmEvent::TextDelta {
                            delta: "\"Rust Parallel Auto Rename\"".to_string(),
                        }),
                        Ok(LlmEvent::Done {
                            finish_reason: Some("stop".to_string()),
                        }),
                    ];
                    return Ok(Box::pin(futures::stream::iter(events)));
                }

                let events = vec![
                    Ok(LlmEvent::TextDelta {
                        delta: "Immediate reply!".to_string(),
                    }),
                    Ok(LlmEvent::Done {
                        finish_reason: Some("stop".to_string()),
                    }),
                ];
                Ok(Box::pin(futures::stream::iter(events)))
            }
        }

        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        let state = AppState::init(home)
            .unwrap()
            .with_provider_override(Arc::new(SlowTitleProvider));
        let app = build_router(state.clone());

        // Setup
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/auth/setup")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"username":"admin","password":"password123"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let setup_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let token = setup_json["token"].as_str().unwrap().to_string();

        // 1. Create thread & send first message -> main run completes well before 250ms title call
        let store = state.profile_store("default").await.unwrap();
        let session = store.create_session("New chat", "chat").unwrap();
        let started = Instant::now();
        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{}/messages", session.id))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"content":"Help me implement parallel thread auto-renaming in Rust"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);

        for _ in 0..40 {
            if !state
                .run_manager
                .is_session_running("default", &session.id)
                .await
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "main run should not be blocked by background auto-rename"
        );

        // Wait for background auto-rename to finish and verify DB + SessionUpdated event
        for _ in 0..40 {
            if store.get_session(&session.id).unwrap().unwrap().title == "Rust Parallel Auto Rename"
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(
            store.get_session(&session.id).unwrap().unwrap().title,
            "Rust Parallel Auto Rename"
        );
        let events = store.list_events_after(&session.id, 0).unwrap();
        assert!(
            events
                .iter()
                .any(|e| e.kind.event_type() == "session_updated")
        );

        // 2. If user manually renames while background auto-rename is in flight, manual title wins
        let session2 = store.create_session("New chat", "chat").unwrap();
        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{}/messages", session2.id))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"content":"Another prompt"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);

        store
            .update_session(&session2.id, Some("My Custom Title"), None, None)
            .unwrap();
        tokio::time::sleep(Duration::from_millis(320)).await;
        assert_eq!(
            store.get_session(&session2.id).unwrap().unwrap().title,
            "My Custom Title"
        );
    }

    #[tokio::test]
    async fn agent_session_manage_tool_renames_and_deletes_threads() {
        struct SessionToolProvider {
            target_delete_id: String,
            turns: std::sync::atomic::AtomicUsize,
        }

        #[async_trait]
        impl LlmProvider for SessionToolProvider {
            async fn stream_chat(&self, req: ChatRequest) -> Result<LlmEventStream> {
                if req.tools.is_empty() {
                    return Ok(Box::pin(futures::stream::iter(vec![
                        Ok(LlmEvent::TextDelta {
                            delta: "Ignored Title".to_string(),
                        }),
                        Ok(LlmEvent::Done {
                            finish_reason: Some("stop".to_string()),
                        }),
                    ])));
                }

                let turn = self.turns.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if turn == 0 {
                    let delete_args = serde_json::json!({
                        "action": "delete",
                        "session_id": self.target_delete_id
                    })
                    .to_string();
                    return Ok(Box::pin(futures::stream::iter(vec![
                        Ok(LlmEvent::ToolCallDelta {
                            index: 0,
                            id: Some("call_rename".to_string()),
                            name: Some("session_manage".to_string()),
                            arguments_delta: r#"{"action":"rename","title":"Agent Chosen Title"}"#
                                .to_string(),
                        }),
                        Ok(LlmEvent::ToolCallDelta {
                            index: 1,
                            id: Some("call_delete".to_string()),
                            name: Some("session_manage".to_string()),
                            arguments_delta: delete_args,
                        }),
                        Ok(LlmEvent::Done {
                            finish_reason: Some("tool_calls".to_string()),
                        }),
                    ])));
                }

                Ok(Box::pin(futures::stream::iter(vec![
                    Ok(LlmEvent::TextDelta {
                        delta: "Done managing your threads.".to_string(),
                    }),
                    Ok(LlmEvent::Done {
                        finish_reason: Some("stop".to_string()),
                    }),
                ])))
            }
        }

        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        let state_init = AppState::init(home.clone()).unwrap();
        let store = state_init.profile_store("default").await.unwrap();
        let obsolete = store.create_session("Obsolete Thread", "chat").unwrap();
        let current = store.create_session("Working Thread", "chat").unwrap();

        let state = state_init.with_provider_override(Arc::new(SessionToolProvider {
            target_delete_id: obsolete.id.clone(),
            turns: std::sync::atomic::AtomicUsize::new(0),
        }));
        let app = build_router(state.clone());

        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/auth/setup")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"username":"admin","password":"password123"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let setup_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let token = setup_json["token"].as_str().unwrap().to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{}/messages", current.id))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"content":"Rename this thread and delete the obsolete one"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);

        for _ in 0..80 {
            if !state
                .run_manager
                .is_session_running("default", &current.id)
                .await
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }

        assert_eq!(
            store.get_session(&current.id).unwrap().unwrap().title,
            "Agent Chosen Title"
        );
        assert!(store.get_session(&obsolete.id).unwrap().is_none());

        let events = store.list_events_after(&current.id, 0).unwrap();
        assert!(
            events
                .iter()
                .any(|e| e.kind.event_type() == "session_updated")
        );
        assert!(
            events
                .iter()
                .any(|e| e.kind.event_type() == "session_deleted")
        );
    }

    #[tokio::test]
    async fn observability_request_id_stats_and_health_details_work() {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        let state = AppState::init(home)
            .unwrap()
            .with_provider_override(Arc::new(MockToolCallingProvider {
                calls: std::sync::atomic::AtomicUsize::new(0),
            }));
        let app = build_router(state.clone());

        // 1. X-Request-Id is generated when absent and propagated when supplied
        let res = app
            .clone()
            .oneshot(Request::get("/api/v1/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let generated_req_id = res
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .expect("x-request-id response header must be present");
        assert!(!generated_req_id.is_empty());

        let res = app
            .clone()
            .oneshot(
                Request::get("/api/v1/health")
                    .header("x-request-id", "req-custom-123")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok()),
            Some("req-custom-123")
        );

        // 2. /stats and /health/details require authentication
        let unauth_stats = app
            .clone()
            .oneshot(Request::get("/api/v1/stats").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(unauth_stats.status(), StatusCode::UNAUTHORIZED);

        let unauth_health = app
            .clone()
            .oneshot(
                Request::get("/api/v1/health/details")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth_health.status(), StatusCode::UNAUTHORIZED);

        // 3. Setup user and execute a multi-turn tool run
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
        let token = serde_json::from_slice::<serde_json::Value>(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap()["token"]
            .as_str()
            .unwrap()
            .to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/sessions")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let session_id = serde_json::from_slice::<serde_json::Value>(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{session_id}/messages"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("x-request-id", "req-run-456")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"content":"Write hello.txt"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);

        for _ in 0..40 {
            if !state
                .run_manager
                .is_session_running("default", &session_id)
                .await
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }

        // 4. Verify /api/v1/stats and /api/v1/usage report turns, TTFT, and tool duration
        for path in ["/api/v1/stats?days=30", "/api/v1/usage?days=30"] {
            let res = app
                .clone()
                .oneshot(
                    Request::get(path)
                        .header("authorization", format!("Bearer {token}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
            let stats: serde_json::Value = serde_json::from_slice(
                &axum::body::to_bytes(res.into_body(), usize::MAX)
                    .await
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(stats["profile"], "default");
            assert_eq!(stats["totals"]["runs_total"], 1);
            assert_eq!(stats["totals"]["runs_completed"], 1);
            assert_eq!(stats["totals"]["turns_total"], 2);
            assert!(stats["totals"]["avg_ttft_ms"].is_number());
            assert_eq!(stats["by_source"]["chat"]["runs"], 1);
            assert_eq!(stats["by_source"]["cron"]["runs"], 0);
            assert_eq!(stats["tools"][0]["tool_name"], "write_file");
            assert_eq!(stats["tools"][0]["calls"], 1);
            assert_eq!(stats["tools"][0]["errors"], 0);
        }

        // 5. Verify /api/v1/health/details reports DB sizes, counts, and observability config
        let res = app
            .clone()
            .oneshot(
                Request::get("/api/v1/health/details")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let details: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(details["status"], "ok");
        assert_eq!(details["profile"], "default");
        assert!(details["storage"]["global_db_bytes"].as_u64().unwrap() > 0);
        assert!(details["storage"]["profile_db_bytes"].as_u64().unwrap() > 0);
        assert_eq!(details["storage"]["profile_runs_count"], 1);
        assert!(details["storage"]["run_events_count"].is_i64());
        assert!(details["storage"]["freelist_pages"].is_u64());
        assert!(details["storage"]["free_bytes"].is_u64());
        assert_eq!(details["observability"]["otlp_enabled"], false);
        assert_eq!(details["observability"]["otlp_capture_content"], false);

        // 6. Verify OpenAPI includes the new endpoints
        let spec = openapi_json_pretty().unwrap();
        let spec_val: serde_json::Value = serde_json::from_str(&spec).unwrap();
        assert!(spec_val["paths"]["/api/v1/stats"].is_object());
        assert!(spec_val["paths"]["/api/v1/health/details"].is_object());
    }

    #[tokio::test]
    async fn parallel_tool_calls_execute_concurrently_and_preserve_result_order() {
        struct ParallelToolsProvider {
            turns: std::sync::atomic::AtomicUsize,
            observed_tool_results: std::sync::Mutex<Vec<String>>,
        }

        #[async_trait::async_trait]
        impl LlmProvider for ParallelToolsProvider {
            async fn stream_chat(&self, req: ChatRequest) -> zhermex_core::Result<LlmEventStream> {
                if req.tools.is_empty() {
                    return Ok(Box::pin(futures::stream::iter(vec![
                        Ok(LlmEvent::TextDelta {
                            delta: "Parallel Tools".to_string(),
                        }),
                        Ok(LlmEvent::Done {
                            finish_reason: Some("stop".to_string()),
                        }),
                    ])));
                }

                let turn = self.turns.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if turn == 0 {
                    // Both commands rendezvous via files in workspace; sequential execution
                    // would time out instead of printing *_SYNCED. The first call sleeps
                    // slightly longer after rendezvous so call_second finishes first.
                    let cmd_first = "touch first.ready; i=0; while [ ! -f second.ready ] && [ $i -lt 150 ]; do sleep 0.02; i=$((i+1)); done; if [ -f second.ready ]; then sleep 0.12; echo FIRST_SYNCED; else echo FIRST_TIMEOUT; fi";
                    let cmd_second = "touch second.ready; i=0; while [ ! -f first.ready ] && [ $i -lt 150 ]; do sleep 0.02; i=$((i+1)); done; if [ -f first.ready ]; then echo SECOND_SYNCED; else echo SECOND_TIMEOUT; fi";
                    return Ok(Box::pin(futures::stream::iter(vec![
                        Ok(LlmEvent::ToolCallDelta {
                            index: 0,
                            id: Some("call_first".to_string()),
                            name: Some("terminal".to_string()),
                            arguments_delta: serde_json::json!({ "command": cmd_first })
                                .to_string(),
                        }),
                        Ok(LlmEvent::ToolCallDelta {
                            index: 1,
                            id: Some("call_second".to_string()),
                            name: Some("terminal".to_string()),
                            arguments_delta: serde_json::json!({ "command": cmd_second })
                                .to_string(),
                        }),
                        Ok(LlmEvent::Done {
                            finish_reason: Some("tool_calls".to_string()),
                        }),
                    ])));
                }

                let mut seen = self.observed_tool_results.lock().unwrap();
                for msg in &req.messages {
                    for part in &msg.parts {
                        if let zhermex_core::traits::ContentPart::ToolResult {
                            tool_call_id, ..
                        } = part
                        {
                            seen.push(tool_call_id.clone());
                        }
                    }
                }

                Ok(Box::pin(futures::stream::iter(vec![
                    Ok(LlmEvent::TextDelta {
                        delta: "Both parallel tools succeeded.".to_string(),
                    }),
                    Ok(LlmEvent::Done {
                        finish_reason: Some("stop".to_string()),
                    }),
                ])))
            }
        }

        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        let provider = Arc::new(ParallelToolsProvider {
            turns: std::sync::atomic::AtomicUsize::new(0),
            observed_tool_results: std::sync::Mutex::new(Vec::new()),
        });
        let state = AppState::init(home)
            .unwrap()
            .with_provider_override(provider.clone());
        let store = state.profile_store("default").await.unwrap();
        let session = store.create_session("Parallel Test", "chat").unwrap();
        let app = build_router(state.clone());

        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/auth/setup")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"username":"admin","password":"password123"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let setup_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let token = setup_json["token"].as_str().unwrap().to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{}/messages", session.id))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"content":"Run both tools in parallel"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);

        for _ in 0..200 {
            if !state
                .run_manager
                .is_session_running("default", &session.id)
                .await
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        assert!(
            !state
                .run_manager
                .is_session_running("default", &session.id)
                .await
        );

        // Both tool calls must have synchronized concurrently and preserved original order.
        let messages = store.list_messages(&session.id).unwrap();
        let tool_msg = messages
            .iter()
            .find(|m| m.role == zhermex_core::traits::MessageRole::Tool)
            .expect("tool result message must be persisted");
        let results: Vec<(&str, &str)> = tool_msg
            .parts
            .iter()
            .filter_map(|p| match p {
                zhermex_core::traits::ContentPart::ToolResult {
                    tool_call_id,
                    content,
                    ..
                } => Some((tool_call_id.as_str(), content.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].0, "call_first");
        assert!(
            results[0].1.contains("FIRST_SYNCED"),
            "call_first did not run concurrently with call_second: {}",
            results[0].1
        );
        assert_eq!(results[1].0, "call_second");
        assert!(
            results[1].1.contains("SECOND_SYNCED"),
            "call_second did not run concurrently with call_first: {}",
            results[1].1
        );

        // Next LLM turn must have seen tool results in the exact original order.
        assert_eq!(
            *provider.observed_tool_results.lock().unwrap(),
            vec!["call_first".to_string(), "call_second".to_string()]
        );

        // Both ToolStarted events must precede the first ToolFinished event, and
        // call_second should finish before call_first.
        let events = store.list_events_after(&session.id, 0).unwrap();
        let started_ids: Vec<&str> = events
            .iter()
            .filter_map(|e| match &e.kind {
                zhermex_core::events::RunEventKind::ToolStarted { tool_call_id, .. } => {
                    Some(tool_call_id.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(started_ids, vec!["call_first", "call_second"]);

        let last_started_pos = events
            .iter()
            .rposition(|e| {
                matches!(
                    e.kind,
                    zhermex_core::events::RunEventKind::ToolStarted { .. }
                )
            })
            .unwrap();
        let first_finished_pos = events
            .iter()
            .position(|e| {
                matches!(
                    e.kind,
                    zhermex_core::events::RunEventKind::ToolFinished { .. }
                )
            })
            .unwrap();
        assert!(
            last_started_pos < first_finished_pos,
            "all tools in a parallel wave must emit ToolStarted before any ToolFinished"
        );
    }

    #[tokio::test]
    async fn apns_devices_routes_and_config_redaction_roundtrip() {
        let dir = tempdir().unwrap();
        let state = AppState::init(HomeLayout::from_root(dir.path())).unwrap();
        let app = build_router(state.clone());

        // Setup initial admin user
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
        let setup_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let token = setup_json["token"].as_str().unwrap().to_string();

        // Register an iOS APNs device
        let dev_token = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/devices/apns")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(format!(
                        r#"{{"device_token":"{dev_token}","environment":"sandbox","label":"iPhone 16"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let reg_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(reg_json["device_token"], dev_token);
        assert_eq!(reg_json["environment"], "sandbox");
        assert_eq!(reg_json["label"], "iPhone 16");

        // Invalid token returns 400
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/devices/apns")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"device_token":"bad"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);

        // List devices returns 1 device
        let res = app
            .clone()
            .oneshot(
                Request::get("/api/v1/devices/apns")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let list_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(list_json["devices"].as_array().unwrap().len(), 1);

        // Save global config with literal APNs private_key, verify redaction & preservation
        let mut cfg = state.config.read().await.clone();
        cfg.notifiers.insert(
            "ios".to_string(),
            zhermex_core::config::NotifierConfig {
                kind: zhermex_core::config::NotifierKind::Apns,
                method: "POST".to_string(),
                url: String::new(),
                headers: std::collections::BTreeMap::new(),
                body_template: None,
                link_mode: zhermex_core::config::NotifierLinkMode::App,
                apns: Some(zhermex_core::config::ApnsConfig {
                    team_id: "KC74NH6SS8".to_string(),
                    key_id: "KEY1234567".to_string(),
                    bundle_id: "com.raphaelgc.zhermex".to_string(),
                    private_key: "-----BEGIN PRIVATE KEY-----\nSECRET\n-----END PRIVATE KEY-----"
                        .to_string(),
                    sandbox: None,
                }),
            },
        );
        let res = app
            .clone()
            .oneshot(
                Request::put("/api/v1/config")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({ "scope": "global", "global": cfg }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let cfg_res: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            cfg_res["global"]["notifiers"]["ios"]["apns"]["private_key"],
            "***REDACTED***"
        );

        // Resaving redacted payload must preserve the original private_key on disk
        let res = app
            .clone()
            .oneshot(
                Request::put("/api/v1/config")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({ "scope": "global", "global": cfg_res["global"] })
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let saved_key = state.config.read().await.notifiers["ios"]
            .apns
            .as_ref()
            .unwrap()
            .private_key
            .clone();
        assert!(saved_key.contains("SECRET"));

        // Delete device returns 204, second delete returns 404
        let res = app
            .clone()
            .oneshot(
                Request::delete(format!("/api/v1/devices/apns/{dev_token}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);

        let res = app
            .oneshot(
                Request::delete(format!("/api/v1/devices/apns/{dev_token}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    struct SlowRunProvider;

    #[async_trait]
    impl LlmProvider for SlowRunProvider {
        async fn stream_chat(&self, req: ChatRequest) -> Result<LlmEventStream> {
            if req.tools.is_empty() {
                let events = vec![
                    Ok(LlmEvent::TextDelta {
                        delta: "Slow task".to_string(),
                    }),
                    Ok(LlmEvent::Done {
                        finish_reason: Some("stop".to_string()),
                    }),
                ];
                return Ok(Box::pin(futures::stream::iter(events)));
            }
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            let events = vec![
                Ok(LlmEvent::ThinkingDelta {
                    delta: "Planning".to_string(),
                }),
                Ok(LlmEvent::TextDelta {
                    delta: "Done".to_string(),
                }),
                Ok(LlmEvent::Done {
                    finish_reason: Some("stop".to_string()),
                }),
            ];
            Ok(Box::pin(futures::stream::iter(events)))
        }
    }

    #[tokio::test]
    async fn live_activity_token_registration_requires_active_run_and_profile_ownership() {
        let dir = tempdir().unwrap();
        let state = AppState::init(HomeLayout::from_root(dir.path()))
            .unwrap()
            .with_provider_override(Arc::new(SlowRunProvider));
        let app = build_router(state.clone());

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
        let setup_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let token = setup_json["token"].as_str().unwrap().to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/profiles")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"slug":"other","display_name":"Other"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);

        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/sessions")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let session_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let session_id = session_json["id"].as_str().unwrap().to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{session_id}/messages"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"content":"Slow task"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);
        let sent_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let run_id = sent_json["run_id"].as_str().unwrap().to_string();

        let activity_token = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

        // Wrong profile cannot attach to the run.
        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/runs/{run_id}/live-activity"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("x-zhermex-profile", "other")
                    .header("content-type", "application/json")
                    .body(Body::from(format!(
                        r#"{{"activity_push_token":"{activity_token}","environment":"sandbox"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);

        // Invalid token rejected.
        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/runs/{run_id}/live-activity"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"activity_push_token":"not-hex"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);

        // Active run of the active profile accepts the token.
        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/runs/{run_id}/live-activity"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(format!(
                        r#"{{"activity_push_token":"{activity_token}","environment":"sandbox"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let reg_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(reg_json["registered"], true);
        assert_eq!(reg_json["run_id"], run_id);
        assert_eq!(reg_json["session_id"], session_id);

        for _ in 0..60 {
            if !state
                .run_manager
                .is_session_running("default", &session_id)
                .await
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }

        // Once the run settled, late token registration returns the terminal
        // status so the app can close its local activity.
        let res = app
            .oneshot(
                Request::post(format!("/api/v1/runs/{run_id}/live-activity"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(format!(
                        r#"{{"activity_push_token":"{activity_token}","environment":"sandbox"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let late_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(late_json["registered"], false);
        assert_eq!(late_json["run_id"], run_id);
        assert_eq!(late_json["session_id"], session_id);
        assert!(
            late_json["run_status"]
                .as_str()
                .is_some_and(|s| s == "completed" || s == "failed" || s == "cancelled")
        );
    }

    #[tokio::test]
    async fn post_response_skill_reflection_runs_asynchronously() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use zhermex_core::traits::{ContentPart, MessageRole};

        struct ReflectionFlowProvider {
            main_calls: AtomicUsize,
            reflection_calls: AtomicUsize,
        }

        #[async_trait]
        impl LlmProvider for ReflectionFlowProvider {
            async fn stream_chat(&self, req: ChatRequest) -> Result<LlmEventStream> {
                let system_text = req
                    .messages
                    .first()
                    .and_then(|m| {
                        m.parts.iter().find_map(|p| match p {
                            ContentPart::Text { text } => Some(text.as_str()),
                            _ => None,
                        })
                    })
                    .unwrap_or("");
                if req.tools.is_empty() {
                    return Ok(Box::pin(futures::stream::iter(vec![
                        Ok(LlmEvent::TextDelta {
                            delta: "Reflect Skill".to_string(),
                        }),
                        Ok(LlmEvent::Done {
                            finish_reason: Some("stop".to_string()),
                        }),
                    ])));
                }
                if system_text.contains("background skill reflection process") {
                    let n = self.reflection_calls.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        let args = serde_json::json!({
                            "action": "create",
                            "name": "ops/deploy",
                            "description": "Deploy procedure",
                            "content": "# Deploy\nRun the deploy script.\n"
                        })
                        .to_string();
                        return Ok(Box::pin(futures::stream::iter(vec![
                            Ok(LlmEvent::ToolCallDelta {
                                index: 0,
                                id: Some("call_reflect_skill".to_string()),
                                name: Some("skill_manage".to_string()),
                                arguments_delta: args,
                            }),
                            Ok(LlmEvent::Done {
                                finish_reason: Some("tool_calls".to_string()),
                            }),
                        ])));
                    }
                    return Ok(Box::pin(futures::stream::iter(vec![
                        Ok(LlmEvent::TextDelta {
                            delta: "none".to_string(),
                        }),
                        Ok(LlmEvent::Done {
                            finish_reason: Some("stop".to_string()),
                        }),
                    ])));
                }

                let turn = self.main_calls.fetch_add(1, Ordering::SeqCst);
                if turn == 0 {
                    Ok(Box::pin(futures::stream::iter(vec![
                        Ok(LlmEvent::ToolCallDelta {
                            index: 0,
                            id: Some("call_main_write".to_string()),
                            name: Some("write_file".to_string()),
                            arguments_delta: r#"{"path":"note.txt","content":"ok"}"#.to_string(),
                        }),
                        Ok(LlmEvent::Done {
                            finish_reason: Some("tool_calls".to_string()),
                        }),
                    ])))
                } else {
                    Ok(Box::pin(futures::stream::iter(vec![
                        Ok(LlmEvent::TextDelta {
                            delta: "Done.".to_string(),
                        }),
                        Ok(LlmEvent::Done {
                            finish_reason: Some("stop".to_string()),
                        }),
                    ])))
                }
            }
        }

        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        let state = AppState::init(home.clone())
            .unwrap()
            .with_provider_override(Arc::new(ReflectionFlowProvider {
                main_calls: AtomicUsize::new(0),
                reflection_calls: AtomicUsize::new(0),
            }));
        let app = build_router(state.clone());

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
        let token = serde_json::from_slice::<serde_json::Value>(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap()["token"]
            .as_str()
            .unwrap()
            .to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/sessions")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let session_id = serde_json::from_slice::<serde_json::Value>(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{session_id}/messages"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"content":"Deploy the stack"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);

        for _ in 0..80 {
            if !state
                .run_manager
                .is_session_running("default", &session_id)
                .await
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }

        let layout = home.profile("default").unwrap();
        let skill_md = layout.skills_dir().join("ops/deploy/SKILL.md");
        for _ in 0..80 {
            if skill_md.is_file() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        assert!(
            skill_md.is_file(),
            "background reflection should create the skill after the response"
        );
        let content = std::fs::read_to_string(&skill_md).unwrap();
        assert!(content.contains("Run the deploy script."));

        // The main transcript must not contain any skill_manage tool call.
        let store = state.profile_store("default").await.unwrap();
        let messages = store.list_messages(&session_id).unwrap();
        assert!(messages.iter().all(|m| m.role != MessageRole::System));
        let used_skill_manage = messages.iter().any(|m| {
            m.parts.iter().any(|p| {
                matches!(
                    p,
                    ContentPart::ToolCall { name, .. } if name == "skill_manage"
                )
            })
        });
        assert!(!used_skill_manage);
    }

    #[tokio::test]
    async fn memory_and_skill_versioning_api_lists_diffs_and_restores() {
        let dir = tempdir().unwrap();
        let state = AppState::init(HomeLayout::from_root(dir.path())).unwrap();
        let app = build_router(state);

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
        let setup_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let token = setup_json["token"].as_str().unwrap().to_string();
        let auth = format!("Bearer {token}");

        // Memory: two edits then restore the first revision.
        for content in ["# Memory\n\nv1\n", "# Memory\n\nv2\n"] {
            let res = app
                .clone()
                .oneshot(
                    Request::put("/api/v1/memory/memory")
                        .header("authorization", &auth)
                        .header("content-type", "application/json")
                        .body(Body::from(
                            serde_json::json!({ "content": content }).to_string(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
        }
        let res = app
            .clone()
            .oneshot(
                Request::get("/api/v1/revisions?kind=memory&target=memory")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let revisions: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        // Pre-existing DEFAULT_MEMORY_MD baseline + two edits = 3 revisions.
        assert_eq!(revisions.as_array().unwrap().len(), 3);
        assert_eq!(revisions[2]["action"], "created");
        assert_eq!(revisions[1]["actor"], "api");
        assert_eq!(revisions[1]["source"], "manual");
        let first_rev_id = revisions[1]["id"].as_str().unwrap().to_string();
        let latest_rev_id = revisions[0]["id"].as_str().unwrap().to_string();

        // Diff against previous revision works on the latest revision too.
        let res = app
            .clone()
            .oneshot(
                Request::get(format!(
                    "/api/v1/revisions/{latest_rev_id}/diff?compare=previous"
                ))
                .header("authorization", &auth)
                .body(Body::empty())
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let prev_diff: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let prev_diff_text = prev_diff["files"][0]["diff"].as_str().unwrap();
        assert!(prev_diff_text.contains("-v1"));
        assert!(prev_diff_text.contains("+v2"));

        // Default diff compares current live file (-) versus the revision (+).
        let res = app
            .clone()
            .oneshot(
                Request::get(format!("/api/v1/revisions/{first_rev_id}/diff"))
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let diff: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let diff_text = diff["files"][0]["diff"].as_str().unwrap();
        assert!(diff_text.contains("-v2"));
        assert!(diff_text.contains("+v1"));

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/revisions/{first_rev_id}/restore"))
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let restored: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(restored["meta"]["action"], "restored");
        assert_eq!(restored["meta"]["source"], "restore");
        assert_ne!(restored["meta"]["id"], latest_rev_id);

        let res = app
            .clone()
            .oneshot(
                Request::get("/api/v1/memory/memory")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let memory: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(memory["content"], "# Memory\n\nv1\n");

        // Skill: create, update, delete then restore the deleted revision.
        let v1 = "---\nname: Deploy\ndescription: Deploy v1\n---\n# V1\n";
        let v2 = "---\nname: Deploy\ndescription: Deploy v2\n---\n# V2\n";
        for content in [v1, v2] {
            let res = app
                .clone()
                .oneshot(
                    Request::put("/api/v1/skills/deploy")
                        .header("authorization", &auth)
                        .header("content-type", "application/json")
                        .body(Body::from(
                            serde_json::json!({ "content": content }).to_string(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
        }
        let res = app
            .clone()
            .oneshot(
                Request::delete("/api/v1/skills/deploy")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);

        let res = app
            .clone()
            .oneshot(
                Request::get("/api/v1/revisions?kind=skill&target=deploy")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let skill_revs: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(skill_revs.as_array().unwrap().len(), 3);
        assert_eq!(skill_revs[0]["action"], "deleted");
        let deleted_id = skill_revs[0]["id"].as_str().unwrap().to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/revisions/{deleted_id}/restore"))
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let res = app
            .oneshot(
                Request::get("/api/v1/skills/deploy")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let detail: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(detail["content"], v2);
    }
}
