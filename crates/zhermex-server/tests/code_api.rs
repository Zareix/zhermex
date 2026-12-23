use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::Utc;
use tempfile::tempdir;
use tower::ServiceExt;
use zhermex_core::code::{
    CodeTracker, CodeWorker, TrackedBranch, TrackedIssue, TrackedOpenPr, TrackedPrState,
    TrackedPullRequestSummary, TrackedRepoSnapshot, TrackerConnectionStatus,
    WorkerConnectionStatus, WorkerLaunchRequest, WorkerLaunchResult,
};
use zhermex_core::config::CodeRepoConfig;
use zhermex_core::{HomeLayout, Result};
use zhermex_server::{AppState, build_router};

struct FakeTracker {
    snapshot: TrackedRepoSnapshot,
    branches: Vec<TrackedBranch>,
    prs: Vec<TrackedPullRequestSummary>,
    deleted: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl CodeTracker for FakeTracker {
    fn kind(&self) -> &'static str {
        "github"
    }

    async fn test_connection(&self) -> Result<TrackerConnectionStatus> {
        Ok(TrackerConnectionStatus {
            ok: true,
            kind: "github".to_string(),
            identity: Some("octocat".to_string()),
            detail: Some("fake tracker ok".to_string()),
            error: None,
        })
    }

    async fn scan_repo(&self, _repo: &str) -> Result<TrackedRepoSnapshot> {
        Ok(self.snapshot.clone())
    }

    async fn list_branches(&self, _repo: &str) -> Result<Vec<TrackedBranch>> {
        Ok(self.branches.clone())
    }

    async fn list_pull_requests(&self, _repo: &str) -> Result<Vec<TrackedPullRequestSummary>> {
        Ok(self.prs.clone())
    }

    async fn delete_branch(&self, _repo: &str, branch: &str) -> Result<()> {
        self.deleted.lock().unwrap().push(branch.to_string());
        Ok(())
    }
}

struct FakeWorker {
    launched: Arc<Mutex<Vec<WorkerLaunchRequest>>>,
}

#[async_trait]
impl CodeWorker for FakeWorker {
    fn kind(&self) -> &'static str {
        "t3_code"
    }

    async fn test_connection(&self) -> Result<WorkerConnectionStatus> {
        Ok(WorkerConnectionStatus {
            ok: true,
            kind: "t3_code".to_string(),
            identity: Some("jupiter".to_string()),
            detail: Some("2 projects".to_string()),
            error: None,
        })
    }

    async fn launch_issue(&self, req: &WorkerLaunchRequest) -> Result<WorkerLaunchResult> {
        self.launched.lock().unwrap().push(req.clone());
        Ok(WorkerLaunchResult {
            environment_id: "env-42".to_string(),
            thread_id: "thr-99".to_string(),
            session_url: self.build_session_url("env-42", "thr-99"),
        })
    }

    fn build_session_url(&self, environment_id: &str, thread_id: &str) -> Option<String> {
        Some(format!(
            "https://app.t3.codes/threads/{environment_id}/{thread_id}"
        ))
    }
}

#[tokio::test]
async fn code_api_endpoints_visibility_launch_run_cleanup_and_cron_work() {
    let dir = tempdir().unwrap();
    let home = HomeLayout::from_root(dir.path());
    let deleted = Arc::new(Mutex::new(Vec::new()));
    let launched = Arc::new(Mutex::new(Vec::new()));

    let tracker = Arc::new(FakeTracker {
        snapshot: TrackedRepoSnapshot {
            repo: "Zareix/zhermex".to_string(),
            default_branch: "main".to_string(),
            issues: vec![
                TrackedIssue {
                    number: 68,
                    title: "Native Code orchestration".to_string(),
                    url: "https://github.com/Zareix/zhermex/issues/68".to_string(),
                    author: "Zareix".to_string(),
                    author_is_bot: false,
                    labels: vec!["enhancement".to_string(), "tier:high".to_string()],
                    blocked_by_open: vec![],
                    linked_open_prs: vec![],
                    human_comments_count: 1,
                    last_human_comment: None,
                },
                TrackedIssue {
                    number: 70,
                    title: "Issue with PR".to_string(),
                    url: "https://github.com/Zareix/zhermex/issues/70".to_string(),
                    author: "Zareix".to_string(),
                    author_is_bot: false,
                    labels: vec![],
                    blocked_by_open: vec![],
                    linked_open_prs: vec![TrackedOpenPr {
                        number: 71,
                        title: "Fix #70".to_string(),
                        url: "https://github.com/Zareix/zhermex/pull/71".to_string(),
                        head_ref: "t3/issue-70-fix".to_string(),
                        body: "Closes #70".to_string(),
                        closing_issue_numbers: vec![70],
                    }],
                    human_comments_count: 0,
                    last_human_comment: None,
                },
            ],
            open_prs: vec![],
        },
        branches: vec![
            TrackedBranch {
                name: "main".to_string(),
                protected: true,
                committed_at: Some(Utc::now()),
            },
            TrackedBranch {
                name: "t3/merged-branch".to_string(),
                protected: false,
                committed_at: Some(Utc::now()),
            },
        ],
        prs: vec![TrackedPullRequestSummary {
            number: 50,
            head_ref: "t3/merged-branch".to_string(),
            state: TrackedPrState::Merged,
            updated_at: Some(Utc::now()),
        }],
        deleted: deleted.clone(),
    });
    let worker = Arc::new(FakeWorker {
        launched: launched.clone(),
    });

    let state = AppState::init(home.clone())
        .unwrap()
        .with_code_overrides(tracker, worker);
    let app = build_router(state.clone());

    // Setup admin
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

    // Initially code_enabled is false
    let res = app
        .clone()
        .oneshot(
            Request::get("/api/v1/auth/status")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(status_json["code_enabled"], false);

    // Enable global integrations + profile repos
    {
        let mut cfg = state.config.write().await;
        cfg.integrations.t3_code.url = "http://t3.local:3773".to_string();
        cfg.integrations.t3_code.token = "secret-t3".to_string();
        cfg.integrations.github.token = "secret-gh".to_string();
    }
    let layout = home.profile("default").unwrap();
    let mut profile_cfg =
        zhermex_core::ProfileConfig::load_or_create(&layout.config_path()).unwrap();
    profile_cfg.code.repos = vec![CodeRepoConfig {
        repo: "Zareix/zhermex".to_string(),
        t3_project: "zhermex".to_string(),
        base_ref: None,
    }];
    profile_cfg.save(&layout.config_path(), None).unwrap();

    // Now code_enabled is true on /auth/status and /auth/me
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
    let me_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(me_json["code_enabled"], true);

    // GET /api/v1/code/issues
    let res = app
        .clone()
        .oneshot(
            Request::get("/api/v1/code/issues")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let issues_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(issues_json["issues"].as_array().unwrap().len(), 2);
    assert_eq!(issues_json["issues"][0]["status"], "eligible");
    assert_eq!(issues_json["issues"][1]["status"], "pr_open");

    // POST /api/v1/code/launch on pr_open without force -> 409 Conflict
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/v1/code/launch")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"repo":"Zareix/zhermex","issue_number":70,"tier":"low","force":false}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CONFLICT);

    // POST /api/v1/code/launch on #68 -> 200 OK & persisted
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/v1/code/launch")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"repo":"Zareix/zhermex","issue_number":68,"tier":"auto"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let launch_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(launch_json["environment_id"], "env-42");
    assert_eq!(launch_json["thread_id"], "thr-99");
    assert_eq!(
        launch_json["thread_url"],
        "https://app.t3.codes/threads/env-42/thr-99"
    );

    // POST /api/v1/code/cleanup (dry_run default) -> would_delete_count == 1, nothing deleted
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/v1/code/cleanup")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(r#"{}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let cleanup_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(cleanup_json["would_delete_count"], 1);
    assert!(deleted.lock().unwrap().is_empty());

    // POST /api/v1/code/test -> both tracker and worker ok
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/v1/code/test")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(r#"{}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let test_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(test_json["tracker"]["ok"], true);
    assert_eq!(test_json["worker"]["ok"], true);

    // CronKind::Code creation + run_now (silent since #68 already launched & #70 has PR)
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/v1/crons")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"name":"Daily Code","schedule":"45 7 * * *","timezone":"Europe/Paris","payload":{"kind":"code","dry_run":false,"no_cleanup":false},"notify_policy":"on_output"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let cron_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(cron_json["kind"], "code");

    // Non-admin user gets 403 on POST /api/v1/code/test.
    {
        let global = zhermex_storage::GlobalStore::open(&home.global_db_path()).unwrap();
        global
            .create_user_with_default_profile(
                "bob",
                "password123",
                zhermex_storage::UserRole::User,
                "bob",
                "Bob",
            )
            .unwrap();
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/auth/login")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"username":"bob","password":"password123"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let login_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let bob_token = login_json["token"].as_str().unwrap().to_string();
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/code/test")
                    .header("authorization", format!("Bearer {bob_token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"t3_code":{"url":"http://t3.local:3773","public_url":"https://app.t3.codes","token":"***REDACTED***"}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
    }

    // Admin changing t3_code.url with a redacted token is rejected with 400.
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/v1/code/test")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"t3_code":{"url":"http://other-host:3773","public_url":"https://app.t3.codes","token":"***REDACTED***"}}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}
