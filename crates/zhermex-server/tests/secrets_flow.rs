use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use futures::stream;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;
use zhermex_core::config::{ProfileConfig, SecretsProviderKind, SecretsToolConfig};
use zhermex_core::secrets::SecretProvider;
use zhermex_core::traits::{ChatRequest, LlmEvent, LlmEventStream, LlmProvider, TokenUsage};
use zhermex_core::{HomeLayout, Result};
use zhermex_server::{AppState, build_router};
use zhermex_tools::secrets::OpenBaoSecretProvider;

/// Mock LLM that calls `request_secret`, then runs `terminal` reading `$WIFI_PASSWORD`,
/// then returns a final reply.
struct SecretFlowLlm {
    turn: Mutex<usize>,
    seen_prompts: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl LlmProvider for SecretFlowLlm {
    async fn stream_chat(&self, req: ChatRequest) -> Result<LlmEventStream> {
        let serialized = serde_json::to_string(&req.messages).unwrap_or_default();
        self.seen_prompts.lock().unwrap().push(serialized);

        let turn = {
            let mut t = self.turn.lock().unwrap();
            let cur = *t;
            *t += 1;
            cur
        };

        let events: Vec<Result<LlmEvent>> = match turn {
            0 => vec![
                Ok(LlmEvent::ToolCallDelta {
                    index: 0,
                    id: Some("call_sec_1".to_string()),
                    name: Some("request_secret".to_string()),
                    arguments_delta: json!({
                        "label": "Wi-Fi password",
                        "description": "Needed to test connection",
                        "name": "WIFI_PASSWORD",
                        "timeout_secs": 30
                    })
                    .to_string(),
                }),
                Ok(LlmEvent::Usage(TokenUsage {
                    prompt_tokens: 10,
                    completion_tokens: 5,
                    total_tokens: 15,
                    ..Default::default()
                })),
                Ok(LlmEvent::Done {
                    finish_reason: Some("tool_calls".to_string()),
                }),
            ],
            1 => vec![
                Ok(LlmEvent::ToolCallDelta {
                    index: 0,
                    id: Some("call_term_1".to_string()),
                    name: Some("terminal".to_string()),
                    arguments_delta: json!({
                        "command": "printf 'len=%d leak=%s\\n' ${#WIFI_PASSWORD} \"$WIFI_PASSWORD\""
                    })
                    .to_string(),
                }),
                Ok(LlmEvent::Done {
                    finish_reason: Some("tool_calls".to_string()),
                }),
            ],
            _ => vec![
                Ok(LlmEvent::TextDelta {
                    delta: "Connected securely.".to_string(),
                }),
                Ok(LlmEvent::Done {
                    finish_reason: Some("stop".to_string()),
                }),
            ],
        };
        Ok(Box::pin(stream::iter(events)))
    }
}

async fn json_req(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    profile: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header("Authorization", format!("Bearer {t}"));
    }
    if let Some(p) = profile {
        builder = builder.header("X-Zhermex-Profile", p);
    }
    let req = if let Some(b) = body {
        builder
            .header("Content-Type", "application/json")
            .body(Body::from(b.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, val)
}

#[tokio::test]
async fn request_secret_end_to_end_never_leaks_to_llm_or_db() {
    let tmp = TempDir::new().unwrap();
    let home = HomeLayout::from_root(tmp.path().to_path_buf());
    let seen_prompts = Arc::new(Mutex::new(Vec::new()));
    let llm = Arc::new(SecretFlowLlm {
        turn: Mutex::new(0),
        seen_prompts: seen_prompts.clone(),
    });
    let state = AppState::init(home).unwrap().with_provider_override(llm);
    let app = build_router(state.clone());

    // Setup admin + second profile to test cross-profile rejection.
    let (status, setup) = json_req(
        &app,
        "POST",
        "/api/v1/auth/setup",
        None,
        None,
        Some(json!({ "username": "alice", "password": "password123!" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let token = setup["token"].as_str().unwrap().to_string();

    let (status, _) = json_req(
        &app,
        "POST",
        "/api/v1/profiles",
        Some(&token),
        None,
        Some(json!({ "slug": "other", "display_name": "Other" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, sess) = json_req(
        &app,
        "POST",
        "/api/v1/sessions",
        Some(&token),
        None,
        Some(json!({ "title": "Secret test" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let session_id = sess["id"].as_str().unwrap().to_string();

    let (status, sent) = json_req(
        &app,
        "POST",
        &format!("/api/v1/sessions/{session_id}/messages"),
        Some(&token),
        None,
        Some(json!({ "content": "Connect to Wi-Fi" })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let run_id = sent["run_id"].as_str().unwrap().to_string();

    // Poll GET /sessions/{id} until pending_secrets shows our request (reconnect recovery).
    let mut request_id = None;
    for _ in 0..100 {
        let (st, detail) = json_req(
            &app,
            "GET",
            &format!("/api/v1/sessions/{session_id}"),
            Some(&token),
            None,
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        if let Some(arr) = detail["pending_secrets"].as_array()
            && let Some(first) = arr.first()
        {
            assert_eq!(first["name"], "WIFI_PASSWORD");
            assert_eq!(first["label"], "Wi-Fi password");
            request_id = first["request_id"].as_str().map(str::to_string);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let request_id = request_id.expect("pending secret request never appeared");

    let secret_plaintext = "UltraSecretWifiPass_98765!";

    // Unauthorized request must fail with 401.
    let (st, _) = json_req(
        &app,
        "POST",
        &format!("/api/v1/runs/{run_id}/secrets/{request_id}"),
        None,
        None,
        Some(json!({ "value": secret_plaintext })),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // Wrong profile must fail with 404.
    let (st, _) = json_req(
        &app,
        "POST",
        &format!("/api/v1/runs/{run_id}/secrets/{request_id}"),
        Some(&token),
        Some("other"),
        Some(json!({ "value": secret_plaintext })),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Correct owner + profile submits the secret.
    let (st, submit_resp) = json_req(
        &app,
        "POST",
        &format!("/api/v1/runs/{run_id}/secrets/{request_id}"),
        Some(&token),
        None,
        Some(json!({ "value": secret_plaintext })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(submit_resp["status"], "provided");

    // Submitting a second time must fail (no longer pending).
    let (st, _) = json_req(
        &app,
        "POST",
        &format!("/api/v1/runs/{run_id}/secrets/{request_id}"),
        Some(&token),
        None,
        Some(json!({ "value": secret_plaintext })),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Wait for run completion.
    let mut final_detail = Value::Null;
    for _ in 0..100 {
        let (_, detail) = json_req(
            &app,
            "GET",
            &format!("/api/v1/sessions/{session_id}"),
            Some(&token),
            None,
            None,
        )
        .await;
        if detail["active_run"].is_null() {
            final_detail = detail;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(final_detail["active_run"].is_null());

    // Terminal saw the real length (26 chars) and redacted the printed secret.
    let messages_json = final_detail["messages"].to_string();
    assert!(messages_json.contains("len=26"));
    assert!(messages_json.contains("[REDACTED:WIFI_PASSWORD]"));
    assert!(!messages_json.contains(secret_plaintext));

    // LLM provider payloads never received the secret.
    for prompt in seen_prompts.lock().unwrap().iter() {
        assert!(!prompt.contains(secret_plaintext));
    }

    // SQLite run_events and raw state.db bytes never contain the secret.
    let store = state.profile_store("default").await.unwrap();
    let events = store.list_events_after(&session_id, 0).unwrap();
    let events_json = serde_json::to_string(&events).unwrap();
    assert!(events_json.contains("secret_requested"));
    assert!(events_json.contains("secret_resolved"));
    assert!(!events_json.contains(secret_plaintext));

    let db_bytes = std::fs::read(state.home.profile("default").unwrap().state_db_path()).unwrap();
    assert!(
        !db_bytes
            .windows(secret_plaintext.len())
            .any(|w| w == secret_plaintext.as_bytes())
    );
}

#[tokio::test]
async fn persistent_secrets_api_and_config_resolution() {
    let tmp = TempDir::new().unwrap();
    let home = HomeLayout::from_root(tmp.path().to_path_buf());
    let state = AppState::init(home).unwrap();
    let app = build_router(state.clone());

    let (status, setup) = json_req(
        &app,
        "POST",
        "/api/v1/auth/setup",
        None,
        None,
        Some(json!({ "username": "admin", "password": "password123!" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let token = setup["token"].as_str().unwrap().to_string();

    // Initially disabled.
    let (st, list) = json_req(&app, "GET", "/api/v1/secrets", Some(&token), None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(list["provider"], "none");
    assert_eq!(list["configured"], false);

    // Enable builtin provider with an explicit test master key in profile config.
    let layout = state.home.profile("default").unwrap();
    let mut pcfg = ProfileConfig::load_or_create(&layout.config_path()).unwrap();
    pcfg.tools.secrets = SecretsToolConfig {
        provider: SecretsProviderKind::Builtin,
        key: Some("super-secret-master-key-for-test".to_string()),
        ..SecretsToolConfig::default()
    };
    pcfg.env.insert(
        "MY_API_KEY".to_string(),
        "Bearer ${SECRET:api_key}".to_string(),
    );
    pcfg.save(&layout.config_path(), None).unwrap();

    // GET /api/v1/config redacts literal tools.secrets.key.
    let (st, cfg_resp) = json_req(&app, "GET", "/api/v1/config", Some(&token), None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        cfg_resp["profile"]["tools"]["secrets"]["key"],
        "***REDACTED***"
    );

    // Store, list, resolve, and delete a secret via API.
    let (st, stored) = json_req(
        &app,
        "PUT",
        "/api/v1/secrets/api_key",
        Some(&token),
        None,
        Some(json!({ "value": "sk_live_resolved_999", "description": "API token" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(stored["name"], "api_key");
    assert!(!stored.to_string().contains("sk_live_resolved_999"));

    let (st, list) = json_req(&app, "GET", "/api/v1/secrets", Some(&token), None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(list["provider"], "builtin");
    assert_eq!(list["configured"], true);
    assert_eq!(list["secrets"].as_array().unwrap().len(), 1);
    assert!(!list.to_string().contains("sk_live_resolved_999"));

    // Search via ?q= matches description & name.
    let (st, filtered) = json_req(
        &app,
        "GET",
        "/api/v1/secrets?q=API%20token",
        Some(&token),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(filtered["secrets"].as_array().unwrap().len(), 1);

    // Description-only PUT updates context without rotating the value.
    let (st, updated) = json_req(
        &app,
        "PUT",
        "/api/v1/secrets/api_key",
        Some(&token),
        None,
        Some(json!({ "description": "Production billing API token" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(updated["description"], "Production billing API token");

    let (st, filtered2) = json_req(
        &app,
        "GET",
        "/api/v1/secrets?q=billing",
        Some(&token),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(filtered2["secrets"].as_array().unwrap().len(), 1);

    // Config resolution substitutes ${SECRET:api_key} cleanly.
    let store = state.profile_store("default").await.unwrap();
    let provider = zhermex_tools::secrets::build_secret_provider(&pcfg.tools.secrets, &store)
        .unwrap()
        .unwrap();
    let resolved_cfg =
        zhermex_tools::secrets::resolve_profile_config_secrets(Some(provider.as_ref()), &pcfg)
            .await;
    assert_eq!(
        resolved_cfg.env.get("MY_API_KEY").map(String::as_str),
        Some("Bearer sk_live_resolved_999")
    );

    let (st, del) = json_req(
        &app,
        "DELETE",
        "/api/v1/secrets/api_key",
        Some(&token),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(del["deleted"], true);
}

#[tokio::test]
async fn openbao_provider_kv_v2_crud_and_prefix_scoping() {
    type KvStore = Arc<Mutex<BTreeMap<String, Value>>>;
    type MetaStore = Arc<Mutex<BTreeMap<String, Value>>>;
    let kv: KvStore = Arc::new(Mutex::new(BTreeMap::new()));
    let meta: MetaStore = Arc::new(Mutex::new(BTreeMap::new()));

    let mock_router = Router::new()
        .route(
            "/v1/secret/data/{*path}",
            get(
                |State((kv, _)): State<(KvStore, MetaStore)>,
                 headers: HeaderMap,
                 Path(path): Path<String>| async move {
                    if headers.get("x-vault-token").and_then(|v| v.to_str().ok()) != Some("bao-tok")
                    {
                        return (StatusCode::FORBIDDEN, Json(json!({ "errors": ["denied"] })));
                    }
                    if headers
                        .get("x-vault-namespace")
                        .and_then(|v| v.to_str().ok())
                        != Some("homelab")
                    {
                        return (StatusCode::FORBIDDEN, Json(json!({ "errors": ["bad ns"] })));
                    }
                    match kv.lock().unwrap().get(&path).cloned() {
                        Some(data) => (StatusCode::OK, Json(json!({ "data": { "data": data } }))),
                        None => (StatusCode::NOT_FOUND, Json(json!({ "errors": [] }))),
                    }
                },
            )
            .post(
                |State((kv, _)): State<(KvStore, MetaStore)>,
                 headers: HeaderMap,
                 Path(path): Path<String>,
                 Json(body): Json<Value>| async move {
                    if headers.get("x-vault-token").and_then(|v| v.to_str().ok()) != Some("bao-tok")
                    {
                        return (StatusCode::FORBIDDEN, Json(json!({ "errors": ["denied"] })));
                    }
                    kv.lock().unwrap().insert(path, body["data"].clone());
                    (StatusCode::OK, Json(json!({ "data": { "version": 1 } })))
                },
            ),
        )
        .route(
            "/v1/secret/metadata/{*path}",
            get(
                |State((kv, meta)): State<(KvStore, MetaStore)>,
                 headers: HeaderMap,
                 Path(path): Path<String>,
                 Query(q): Query<BTreeMap<String, String>>| async move {
                    if headers.get("x-vault-token").and_then(|v| v.to_str().ok()) != Some("bao-tok")
                    {
                        return (StatusCode::FORBIDDEN, Json(json!({ "errors": ["denied"] })));
                    }
                    if q.get("list").map(String::as_str) == Some("true") {
                        let prefix = format!("{}/", path.trim_matches('/'));
                        let keys: Vec<String> = kv
                            .lock()
                            .unwrap()
                            .keys()
                            .filter_map(|k| k.strip_prefix(&prefix).map(str::to_string))
                            .collect();
                        return (StatusCode::OK, Json(json!({ "data": { "keys": keys } })));
                    }
                    if !kv.lock().unwrap().contains_key(&path) {
                        return (StatusCode::NOT_FOUND, Json(json!({ "errors": [] })));
                    }
                    let custom = meta
                        .lock()
                        .unwrap()
                        .get(&path)
                        .cloned()
                        .unwrap_or_else(|| json!({}));
                    (
                        StatusCode::OK,
                        Json(json!({
                            "data": {
                                "custom_metadata": custom,
                                "created_time": "2026-01-01T00:00:00Z",
                                "updated_time": "2026-01-02T00:00:00Z"
                            }
                        })),
                    )
                },
            )
            .post(
                |State((_, meta)): State<(KvStore, MetaStore)>,
                 headers: HeaderMap,
                 Path(path): Path<String>,
                 Json(body): Json<Value>| async move {
                    if headers.get("x-vault-token").and_then(|v| v.to_str().ok()) != Some("bao-tok")
                    {
                        return (StatusCode::FORBIDDEN, Json(json!({ "errors": ["denied"] })));
                    }
                    meta.lock()
                        .unwrap()
                        .insert(path, body["custom_metadata"].clone());
                    (StatusCode::NO_CONTENT, Json(json!({})))
                },
            )
            .delete(
                |State((kv, meta)): State<(KvStore, MetaStore)>,
                 headers: HeaderMap,
                 Path(path): Path<String>| async move {
                    if headers.get("x-vault-token").and_then(|v| v.to_str().ok()) != Some("bao-tok")
                    {
                        return (StatusCode::FORBIDDEN, Json(json!({ "errors": ["denied"] })));
                    }
                    meta.lock().unwrap().remove(&path);
                    let removed = kv.lock().unwrap().remove(&path).is_some();
                    if removed {
                        (StatusCode::NO_CONTENT, Json(json!({})))
                    } else {
                        (StatusCode::NOT_FOUND, Json(json!({})))
                    }
                },
            ),
        )
        .with_state((kv.clone(), meta.clone()));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    // Seed an entry outside our profile prefix to verify strict isolation.
    kv.lock().unwrap().insert(
        "zhermex/other/personal_pw".to_string(),
        json!({ "value": "do-not-touch" }),
    );

    let provider = OpenBaoSecretProvider::new(
        format!("http://{addr}"),
        "bao-tok".to_string(),
        "secret".to_string(),
        "zhermex/default".to_string(),
        Some("homelab".to_string()),
    )
    .unwrap();

    provider
        .set("db_pass", "pg_secret_42", Some("Postgres homelab DB"))
        .await
        .unwrap();
    assert_eq!(
        provider.get("db_pass").await.unwrap().as_deref(),
        Some("pg_secret_42")
    );

    let listed = provider.list().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "db_pass");
    assert_eq!(
        listed[0].description.as_deref(),
        Some("Postgres homelab DB")
    );

    assert!(
        provider
            .update_description("db_pass", Some("Postgres primary"))
            .await
            .unwrap()
    );
    let listed2 = provider.list().await.unwrap();
    assert_eq!(listed2[0].description.as_deref(), Some("Postgres primary"));
    assert_eq!(
        provider.get("db_pass").await.unwrap().as_deref(),
        Some("pg_secret_42")
    );

    assert!(provider.delete("db_pass").await.unwrap());
    assert!(!provider.delete("db_pass").await.unwrap());
    assert_eq!(provider.get("db_pass").await.unwrap(), None);
    // Other profile's key untouched.
    assert!(kv.lock().unwrap().contains_key("zhermex/other/personal_pw"));
}
