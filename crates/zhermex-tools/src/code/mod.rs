pub mod engine;
pub mod github;
pub mod prompt;
pub mod t3;
pub mod tool;

use std::sync::Arc;

use zhermex_core::code::{
    CodeTestResult, CodeTracker, CodeWorker, TrackerConnectionStatus, WorkerConnectionStatus,
};
use zhermex_core::config::{GlobalConfig, ProfileConfig};
use zhermex_core::secrets::SecretProvider;
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::ProfileStore;

use crate::secrets::resolve_integrations_config_secrets;
use engine::CodeEngine;
use github::GitHubCodeTracker;
use t3::T3CodeWorker;

/// Builds the configured `CodeTracker` and `CodeWorker` from resolved global integrations.
pub async fn build_code_tracker_and_worker(
    global: &GlobalConfig,
    secret_provider: Option<&dyn SecretProvider>,
) -> Result<(Arc<dyn CodeTracker>, Arc<dyn CodeWorker>)> {
    let integrations =
        resolve_integrations_config_secrets(secret_provider, &global.integrations).await;
    if !integrations.github.is_configured() {
        return Err(ZhermexError::Config(
            "integrations.github.token is not configured".to_string(),
        ));
    }
    if !integrations.t3_code.is_configured() {
        return Err(ZhermexError::Config(
            "integrations.t3_code is not configured (requires url and token)".to_string(),
        ));
    }
    let tracker: Arc<dyn CodeTracker> = Arc::new(GitHubCodeTracker::new(integrations.github.token));
    let worker: Arc<dyn CodeWorker> = Arc::new(T3CodeWorker::new(
        integrations.t3_code.url,
        integrations.t3_code.public_url,
        integrations.t3_code.thread_url_template,
        integrations.t3_code.token,
    ));
    Ok((tracker, worker))
}

/// Builds a `CodeEngine` for the active profile.
pub async fn build_code_engine(
    global: &GlobalConfig,
    profile: &ProfileConfig,
    store: ProfileStore,
    secret_provider: Option<&dyn SecretProvider>,
) -> Result<CodeEngine> {
    if profile.code.repos.is_empty() {
        return Err(ZhermexError::Config(
            "code.repos is not configured for this profile".to_string(),
        ));
    }
    let (tracker, worker) = build_code_tracker_and_worker(global, secret_provider).await?;
    Ok(CodeEngine::new(
        tracker,
        worker,
        store,
        profile.code.clone(),
    ))
}

/// Probes tracker + worker connectivity without panicking on configuration errors.
pub async fn test_code_connections(
    global: &GlobalConfig,
    secret_provider: Option<&dyn SecretProvider>,
) -> CodeTestResult {
    match build_code_tracker_and_worker(global, secret_provider).await {
        Ok((tracker, worker)) => {
            let (tracker_res, worker_res) =
                tokio::join!(tracker.test_connection(), worker.test_connection());
            let tracker_status = match tracker_res {
                Ok(status) => status,
                Err(err) => TrackerConnectionStatus {
                    ok: false,
                    kind: tracker.kind().to_string(),
                    identity: None,
                    detail: None,
                    error: Some(err.to_string()),
                },
            };
            let worker_status = match worker_res {
                Ok(status) => status,
                Err(err) => WorkerConnectionStatus {
                    ok: false,
                    kind: worker.kind().to_string(),
                    identity: None,
                    detail: None,
                    error: Some(err.to_string()),
                },
            };
            CodeTestResult {
                tracker: tracker_status,
                worker: worker_status,
            }
        }
        Err(err) => {
            let message = err.to_string();
            CodeTestResult {
                tracker: TrackerConnectionStatus {
                    ok: false,
                    kind: "github".to_string(),
                    identity: None,
                    detail: None,
                    error: Some(message.clone()),
                },
                worker: WorkerConnectionStatus {
                    ok: false,
                    kind: "t3_code".to_string(),
                    identity: None,
                    detail: None,
                    error: Some(message),
                },
            }
        }
    }
}
