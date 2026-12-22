use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;
use tracing_subscriber::layer::SubscriberExt;
use zhermex_core::profile::HomeLayout;
use zhermex_server::{AppState, build_router};

#[derive(Clone, Default)]
struct CaptureWriter(Arc<Mutex<Vec<u8>>>);

impl Write for CaptureWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn structured_logs_cover_lifecycle_and_redact_secrets() {
    let buf = CaptureWriter::default();
    let make = {
        let b = buf.clone();
        move || b.clone()
    };
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .with_writer(make)
            .with_target(true)
            .with_ansi(false)
            .json()
            .flatten_event(true)
            .with_current_span(true)
            .with_span_list(false),
    );
    // Dedicated integration-test binary: global default guarantees deterministic
    // callsite interest across all Tokio worker & spawned tasks.
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let home = HomeLayout::from_root(dir.path());
    home.ensure_initialized().unwrap();
    let state = AppState::init(home.clone()).unwrap();
    let app = build_router(state.clone());

    let secret_password = "SuperSecretPassword-987654!";
    let secret_config_val = "sk-live-do-not-log-this-value";
    let secret_skill_body = "TOP_SECRET_SKILL_BODY_NEVER_LOG";
    let secret_memory_body = "TOP_SECRET_MEMORY_BODY_NEVER_LOG";

    // 1. Setup first admin user (emits auth.login with method="setup")
    let setup_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/setup")
                .header("content-type", "application/json")
                .header("x-request-id", "req-obs-setup")
                .body(Body::from(
                    serde_json::json!({
                        "username": "alice",
                        "password": secret_password
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(setup_res.status(), StatusCode::CREATED);

    // 2. Failed login (emits auth.login_failed without logging credentials)
    let bad_login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header("content-type", "application/json")
                .header("x-request-id", "req-obs-bad-login")
                .body(Body::from(
                    serde_json::json!({
                        "username": "alice",
                        "password": "WrongPassword-12345!"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_login.status(), StatusCode::UNAUTHORIZED);

    // 3. Valid login (emits auth.login with method="password")
    let login_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header("content-type", "application/json")
                .header("x-request-id", "req-obs-login")
                .body(Body::from(
                    serde_json::json!({
                        "username": "alice",
                        "password": secret_password
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login_res.status(), StatusCode::OK);
    let login_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(login_res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    let raw_login_token = login_json["token"].as_str().unwrap().to_string();
    let auth_header = format!("Bearer {raw_login_token}");

    // 4. Create & revoke API token (emits auth.token_created & auth.token_revoked)
    let tok_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/tokens")
                .header("authorization", &auth_header)
                .header("content-type", "application/json")
                .header("x-request-id", "req-obs-tok-create")
                .body(Body::from(
                    serde_json::json!({ "label": "ci", "ttl_days": 7 }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(tok_res.status(), StatusCode::CREATED);
    let tok_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(tok_res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    let created_token_id = tok_json["record"]["id"].as_str().unwrap().to_string();
    let created_raw_token = tok_json["token"].as_str().unwrap().to_string();

    let rev_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/auth/tokens/{created_token_id}"))
                .header("authorization", &auth_header)
                .header("x-request-id", "req-obs-tok-revoke")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rev_res.status(), StatusCode::NO_CONTENT);

    // 5. Patch profile config (emits config.patched with changed_keys & backup_path, no secret values)
    let cfg_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/config")
                .header("authorization", &auth_header)
                .header("content-type", "application/json")
                .header("x-request-id", "req-obs-config")
                .body(Body::from(
                    serde_json::json!({
                        "scope": "profile",
                        "yaml": format!("env:\n  SECRET_KEY: \"{secret_config_val}\"\n")
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cfg_res.status(), StatusCode::OK);

    // 6. Skill create -> update -> delete (emits skill.created, skill.updated, skill.deleted)
    for (req_id, suffix) in [("req-obs-sk-create", "v1"), ("req-obs-sk-update", "v2")] {
        let sk_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/v1/skills/obs-demo")
                    .header("authorization", &auth_header)
                    .header("content-type", "application/json")
                    .header("x-request-id", req_id)
                    .body(Body::from(
                        serde_json::json!({
                            "content": format!("---\nname: Demo\ndescription: Test\n---\n{secret_skill_body}-{suffix}")
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sk_res.status(), StatusCode::OK);
    }
    let sk_del = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/v1/skills/obs-demo")
                .header("authorization", &auth_header)
                .header("x-request-id", "req-obs-sk-del")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sk_del.status(), StatusCode::NO_CONTENT);

    // 7. Memory update (emits memory.updated without body)
    let mem_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/memory/memory")
                .header("authorization", &auth_header)
                .header("content-type", "application/json")
                .header("x-request-id", "req-obs-mem")
                .body(Body::from(
                    serde_json::json!({ "content": secret_memory_body }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(mem_res.status(), StatusCode::OK);

    // 8. Session create + SSE connect/disconnect + delete
    let sess_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/sessions")
                .header("authorization", &auth_header)
                .header("content-type", "application/json")
                .header("x-request-id", "req-obs-sess-create")
                .body(Body::from(
                    serde_json::json!({ "title": "Obs Test" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sess_res.status(), StatusCode::CREATED);
    let sess_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(sess_res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    let session_id = sess_json["id"].as_str().unwrap().to_string();

    {
        let sse_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/v1/sessions/{session_id}/stream?after_seq=0"))
                    .header("authorization", &auth_header)
                    .header("x-request-id", "req-obs-sse")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sse_res.status(), StatusCode::OK);
        drop(sse_res);
    }

    // 9. Script cron run (failing exit code -> cron.started + cron.failed with request_id)
    let cron_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/crons")
                .header("authorization", &auth_header)
                .header("content-type", "application/json")
                .header("x-request-id", "req-obs-cron-create")
                .body(Body::from(
                    serde_json::json!({
                        "name": "obs-fail-cron",
                        "schedule": "0 0 * * *",
                        "payload": {
                            "kind": "script",
                            "command": "exit 1"
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cron_res.status(), StatusCode::CREATED);
    let cron_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(cron_res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    let cron_id = cron_json["id"].as_str().unwrap().to_string();

    let run_cron_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/crons/{cron_id}/run"))
                .header("authorization", &auth_header)
                .header("x-request-id", "req-obs-cron-run")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(run_cron_res.status(), StatusCode::ACCEPTED);

    // Wait briefly for the detached failing script cron to emit cron.failed.
    for _ in 0..40 {
        let snapshot = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        if snapshot.contains("\"cron.failed\"") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let del_sess = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/sessions/{session_id}"))
                .header("authorization", &auth_header)
                .header("x-request-id", "req-obs-sess-del")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_sess.status(), StatusCode::NO_CONTENT);

    // 10. Logout (emits auth.logout)
    let logout_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/logout")
                .header("authorization", &auth_header)
                .header("x-request-id", "req-obs-logout")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(logout_res.status(), StatusCode::NO_CONTENT);

    let raw_logs = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    let entries: Vec<serde_json::Value> = raw_logs
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("valid NDJSON line"))
        .collect();

    let has_event = |name: &str, req_id: &str| {
        entries
            .iter()
            .any(|e| e["event"] == name && e["request_id"] == req_id)
    };

    assert!(has_event("auth.login", "req-obs-setup"));
    assert!(has_event("auth.login_failed", "req-obs-bad-login"));
    assert!(has_event("auth.login", "req-obs-login"));
    assert!(has_event("auth.token_created", "req-obs-tok-create"));
    assert!(has_event("auth.token_revoked", "req-obs-tok-revoke"));
    assert!(has_event("config.patched", "req-obs-config"));
    assert!(has_event("skill.created", "req-obs-sk-create"));
    assert!(has_event("skill.updated", "req-obs-sk-update"));
    assert!(has_event("skill.deleted", "req-obs-sk-del"));
    let skill_created = entries
        .iter()
        .find(|e| e["event"] == "skill.created" && e["request_id"] == "req-obs-sk-create")
        .unwrap();
    assert_eq!(skill_created["source"], "requested");
    assert!(skill_created["size_bytes"].as_u64().unwrap() > 0);
    assert!(has_event("memory.updated", "req-obs-mem"));
    assert!(has_event("session.created", "req-obs-sess-create"));
    assert!(has_event("stream.connected", "req-obs-sse"));
    assert!(has_event("stream.disconnected", "req-obs-sse"));
    assert!(has_event("cron.started", "req-obs-cron-run"));
    assert!(has_event("cron.failed", "req-obs-cron-run"));
    assert!(has_event("session.deleted", "req-obs-sess-del"));
    assert!(has_event("auth.logout", "req-obs-logout"));
    assert!(has_event("http.request.completed", "req-obs-login"));

    let config_event = entries
        .iter()
        .find(|e| e["event"] == "config.patched" && e["request_id"] == "req-obs-config")
        .unwrap();
    assert_eq!(config_event["scope"], "profile");
    assert!(
        config_event["changed_keys"]
            .as_str()
            .unwrap()
            .contains("env.SECRET_KEY")
    );
    assert!(!config_event["backup_path"].as_str().unwrap().is_empty());

    // Strict redaction assertions: zero secrets or private bodies anywhere in logs.
    assert!(!raw_logs.contains(secret_password));
    assert!(!raw_logs.contains("WrongPassword-12345!"));
    assert!(!raw_logs.contains(&raw_login_token));
    assert!(!raw_logs.contains(&created_raw_token));
    assert!(!raw_logs.contains(secret_config_val));
    assert!(!raw_logs.contains(secret_skill_body));
    assert!(!raw_logs.contains(secret_memory_body));
}
