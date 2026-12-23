use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use chrono::{Duration as ChronoDuration, Utc};
use sha2::{Digest, Sha256};
use tokio::sync::RwLock;
use zhermex_core::code::{CodeTracker, CodeWorker};
use zhermex_core::config::{ProviderConfig, RetentionConfig};
use zhermex_core::traits::LlmProvider;
use zhermex_core::{GlobalConfig, HomeLayout, Result, ZhermexError};
use zhermex_storage::{GlobalStore, ProfileStore, UserRole};
use zhermex_tools::mcp::McpClientManager;

use crate::crons::CronEngine;
use crate::runs::RunManager;

/// Minimum freelist pages (~1 MiB at 4 KiB pages) before automatic maintenance
/// runs `incremental_vacuum` / `VACUUM`, avoiding work on nearly-compact DBs.
const AUTO_VACUUM_MIN_FREELIST_PAGES: u64 = 256;

/// Cached LLM provider instances: reused `reqwest` connection pools and
/// preserved `models_cache` across turns. Keyed by provider name, storing
/// `(config fingerprint, Arc<dyn LlmProvider>)`.
type ProviderCache = HashMap<String, (String, Arc<dyn LlmProvider>)>;

#[derive(Clone)]
pub struct AppState {
    pub home: HomeLayout,
    pub config: Arc<RwLock<GlobalConfig>>,
    pub global_store: GlobalStore,
    pub run_manager: RunManager,
    pub mcp_manager: McpClientManager,
    pub cron_engine: CronEngine,
    pub started_at: Instant,
    profile_stores: Arc<RwLock<HashMap<String, ProfileStore>>>,
    provider_cache: Arc<RwLock<ProviderCache>>,
    provider_override: Option<Arc<dyn LlmProvider>>,
    code_tracker_override: Option<Arc<dyn CodeTracker>>,
    code_worker_override: Option<Arc<dyn CodeWorker>>,
    memory_reclaim: Option<fn()>,
}

impl AppState {
    pub fn init(home: HomeLayout) -> Result<Self> {
        let config = Arc::new(RwLock::new(home.ensure_initialized()?));
        let global_store = GlobalStore::open(&home.global_db_path())?;
        let mcp_manager = McpClientManager::with_profiles_dir(home.profiles_dir());
        let run_manager = RunManager::new().with_live_activity_config(config.clone());

        let state = Self {
            home,
            config,
            global_store,
            run_manager,
            mcp_manager,
            cron_engine: CronEngine::new(),
            started_at: Instant::now(),
            profile_stores: Arc::new(RwLock::new(HashMap::new())),
            provider_cache: Arc::new(RwLock::new(HashMap::new())),
            provider_override: None,
            code_tracker_override: None,
            code_worker_override: None,
            memory_reclaim: None,
        };

        state.bootstrap_admin_from_env()?;
        Ok(state)
    }

    pub fn with_provider_override(mut self, provider: Arc<dyn LlmProvider>) -> Self {
        self.provider_override = Some(provider);
        self
    }

    pub fn with_code_overrides(
        mut self,
        tracker: Arc<dyn CodeTracker>,
        worker: Arc<dyn CodeWorker>,
    ) -> Self {
        self.code_tracker_override = Some(tracker);
        self.code_worker_override = Some(worker);
        self
    }

    pub fn code_overrides(&self) -> Option<(Arc<dyn CodeTracker>, Arc<dyn CodeWorker>)> {
        Some((
            self.code_tracker_override.clone()?,
            self.code_worker_override.clone()?,
        ))
    }

    /// Registers an optional allocator-reclaim callback (e.g. `mi_collect(true)`)
    /// invoked at the end of each maintenance pass so freed pages return to the OS
    /// while the server is idle.
    pub fn with_memory_reclaim(mut self, reclaim: fn()) -> Self {
        self.memory_reclaim = Some(reclaim);
        self
    }

    pub fn provider_override(&self) -> Option<Arc<dyn LlmProvider>> {
        self.provider_override.clone()
    }

    /// Initializes the first admin account from env vars when the DB has no users yet.
    fn bootstrap_admin_from_env(&self) -> Result<()> {
        if self.global_store.user_count()? > 0 {
            return Ok(());
        }

        let Ok(username) = std::env::var("ZHERMEX_ADMIN_USER") else {
            return Ok(());
        };
        let Ok(password) = std::env::var("ZHERMEX_ADMIN_PASSWORD") else {
            return Ok(());
        };

        if username.trim().is_empty() || password.is_empty() {
            return Ok(());
        }

        let (_user, profile) = self.global_store.create_user_with_default_profile(
            &username,
            &password,
            UserRole::Admin,
            "default",
            "Default",
        )?;
        self.ensure_profile_on_disk(&profile.slug)?;
        tracing::info!(username = %username, profile = %profile.slug, "bootstrapped initial admin user from env");
        Ok(())
    }

    pub fn ensure_profile_on_disk(&self, slug: &str) -> Result<ProfileStore> {
        let layout = self.home.profile(slug)?;
        layout.ensure_initialized()?;
        let auto_vacuum_migrate = self
            .config
            .try_read()
            .map(|c| c.storage.auto_vacuum_migrate)
            .unwrap_or(true);
        ProfileStore::open_with_options(&layout.state_db_path(), auto_vacuum_migrate)
    }

    /// Returns the cached provider for `provider_name`, rebuilding it when the
    /// provider config fingerprint changed. The fingerprint is a SHA-256 of the
    /// serialized config so raw secrets are not duplicated in memory.
    pub async fn get_or_build_provider(
        &self,
        provider_name: &str,
        cfg: &ProviderConfig,
    ) -> Result<Arc<dyn LlmProvider>> {
        let fingerprint = {
            let serialized = serde_json::to_string(cfg).map_err(|e| {
                ZhermexError::Config(format!("failed to serialize provider config: {e}"))
            })?;
            hex::encode(Sha256::digest(serialized.as_bytes()))
        };

        if let Some((fp, provider)) = self.provider_cache.read().await.get(provider_name)
            && *fp == fingerprint
        {
            return Ok(provider.clone());
        }

        let built = zhermex_providers::build_provider(cfg)?;
        self.provider_cache
            .write()
            .await
            .insert(provider_name.to_string(), (fingerprint, built.clone()));
        Ok(built)
    }

    /// Snapshot of the currently loaded profile stores (for maintenance work).
    pub(crate) async fn loaded_profile_stores(&self) -> Vec<(String, ProfileStore)> {
        self.profile_stores
            .read()
            .await
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// One maintenance pass: reap idle MCP clients, prune idle SSE channels,
    /// prune expired sessions / orphan uploads, apply opt-in storage retention
    /// + vacuum, and checkpoint the WALs.
    pub(crate) async fn run_maintenance_pass(&self) {
        let reaped = self
            .mcp_manager
            .reap_idle(std::time::Duration::from_secs(15 * 60))
            .await;
        if reaped > 0 {
            tracing::info!(count = reaped, "reaped idle MCP server connections");
        }
        let pruned_channels = self.run_manager.prune_idle_channels().await;
        if pruned_channels > 0 {
            tracing::debug!(count = pruned_channels, "pruned idle session channels");
        }

        let retention = self.config.read().await.storage.retention;
        if retention.enabled
            && let Ok(profiles) = self.global_store.list_all_profiles()
        {
            // Ensure dormant profiles with an existing state.db are also maintained.
            for profile in profiles {
                if let Ok(layout) = self.home.profile(&profile.slug)
                    && layout.state_db_path().is_file()
                {
                    let _ = self.profile_store(&profile.slug).await;
                }
            }
        }

        for (slug, store) in self.loaded_profile_stores().await {
            self.prune_orphan_uploads(&slug, &store).await;
            if retention.enabled {
                self.run_profile_retention(&slug, &store, retention).await;
            }
            if let Err(err) = tokio::task::spawn_blocking({
                let store = store.clone();
                move || store.checkpoint_wal_passive()
            })
            .await
            {
                tracing::debug!(error = ?err, profile = %slug, "profile WAL checkpoint failed");
            }
        }

        let global = self.global_store.clone();
        if let Ok(Ok(expired)) = tokio::task::spawn_blocking(move || {
            let expired = global.prune_expired_sessions()?;
            global.checkpoint_wal_passive()?;
            Ok::<_, ZhermexError>(expired)
        })
        .await
            && expired > 0
        {
            tracing::debug!(count = expired, "pruned expired auth sessions");
        }

        if let Some(reclaim) = self.memory_reclaim {
            let _ = tokio::task::spawn_blocking(reclaim).await;
        }
    }

    async fn run_profile_retention(
        &self,
        slug: &str,
        store: &ProfileStore,
        retention: RetentionConfig,
    ) {
        let mut upload_freed_bytes = 0u64;
        let outcome = if retention.has_any_cutoff() {
            match tokio::task::spawn_blocking({
                let store = store.clone();
                move || store.apply_retention(&retention, Utc::now())
            })
            .await
            {
                Ok(Ok(outcome)) => {
                    if !outcome.attachment_files.is_empty()
                        && let Ok(layout) = self.home.profile(slug)
                    {
                        let uploads_dir = layout.uploads_dir();
                        for name in &outcome.attachment_files {
                            let p = uploads_dir.join(name);
                            if let Ok(meta) = tokio::fs::metadata(&p).await {
                                upload_freed_bytes = upload_freed_bytes.saturating_add(meta.len());
                            }
                            let _ = tokio::fs::remove_file(p).await;
                        }
                    }
                    Some(outcome)
                }
                Ok(Err(err)) => {
                    tracing::warn!(error = %err, profile = %slug, "storage retention failed");
                    None
                }
                Err(err) => {
                    tracing::warn!(error = ?err, profile = %slug, "storage retention task failed");
                    None
                }
            }
        } else {
            None
        };

        let mut vacuum_freed_bytes = 0u64;
        if retention.vacuum {
            match tokio::task::spawn_blocking({
                let store = store.clone();
                move || store.vacuum_free_pages(AUTO_VACUUM_MIN_FREELIST_PAGES, false)
            })
            .await
            {
                Ok(Ok(vac)) if vac.ran => {
                    vacuum_freed_bytes = vac.freed_bytes;
                    tracing::info!(
                        event = "storage.vacuum.completed",
                        profile = %slug,
                        mode = vac.mode,
                        pages_freed = vac.pages_freed,
                        freed_bytes = vac.freed_bytes,
                        duration_ms = vac.duration_ms,
                        "storage.vacuum.completed"
                    );
                }
                Ok(Ok(_)) => {}
                Ok(Err(err)) => {
                    tracing::warn!(error = %err, profile = %slug, "storage vacuum failed");
                }
                Err(err) => {
                    tracing::warn!(error = ?err, profile = %slug, "storage vacuum task failed");
                }
            }
        }

        if let Some(outcome) = outcome
            && !outcome.is_empty()
        {
            tracing::info!(
                event = "storage.retention.removed",
                profile = %slug,
                sessions = outcome.sessions_deleted,
                messages = outcome.messages_deleted,
                run_events = outcome.run_events_deleted,
                run_events_days = ?retention.run_events_days,
                freed_bytes = upload_freed_bytes.saturating_add(vacuum_freed_bytes),
                "storage.retention.removed"
            );
        }
    }

    pub async fn profile_store(&self, slug: &str) -> Result<ProfileStore> {
        if let Some(existing) = self.profile_stores.read().await.get(slug).cloned() {
            return Ok(existing);
        }

        let store = self.ensure_profile_on_disk(slug)?;
        self.prune_orphan_uploads(slug, &store).await;
        self.profile_stores
            .write()
            .await
            .insert(slug.to_string(), store.clone());
        Ok(store)
    }

    /// Best-effort cleanup of abandoned draft uploads (never linked to a
    /// session or message) older than 24h, so failed sends don't pile up.
    async fn prune_orphan_uploads(&self, slug: &str, store: &ProfileStore) {
        let cutoff = (Utc::now() - ChronoDuration::hours(24)).to_rfc3339();
        let removed = match store.prune_orphan_attachments(&cutoff) {
            Ok(names) => names,
            Err(err) => {
                tracing::debug!(error = %err, profile = %slug, "orphan attachment prune failed");
                return;
            }
        };
        if removed.is_empty() {
            return;
        }
        if let Ok(layout) = self.home.profile(slug) {
            for name in removed {
                let _ = tokio::fs::remove_file(layout.uploads_dir().join(name)).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tempfile::tempdir;
    use zhermex_core::HomeLayout;

    use super::AppState;

    static RECLAIM_CALLS: AtomicUsize = AtomicUsize::new(0);

    fn count_reclaim() {
        RECLAIM_CALLS.fetch_add(1, Ordering::SeqCst);
    }

    #[tokio::test]
    async fn maintenance_pass_invokes_memory_reclaim_hook() {
        let dir = tempdir().unwrap();
        let before = RECLAIM_CALLS.load(Ordering::SeqCst);
        let state = AppState::init(HomeLayout::from_root(dir.path()))
            .unwrap()
            .with_memory_reclaim(count_reclaim);

        state.run_maintenance_pass().await;

        assert!(RECLAIM_CALLS.load(Ordering::SeqCst) > before);
    }

    #[tokio::test]
    async fn maintenance_pass_respects_opt_in_retention() {
        let dir = tempdir().unwrap();
        let state = AppState::init(HomeLayout::from_root(dir.path())).unwrap();
        let store = state.profile_store("default").await.unwrap();
        let session = store.create_session("Old archived", "chat").unwrap();
        store
            .update_session(&session.id, None, Some(true), None)
            .unwrap();

        // Configure 0-day cutoff while keeping `enabled: false` (default opt-in).
        {
            let mut cfg = state.config.write().await;
            cfg.storage.retention.enabled = false;
            cfg.storage.retention.archived_sessions_days = Some(0);
        }
        state.run_maintenance_pass().await;
        assert!(
            store.get_session(&session.id).unwrap().is_some(),
            "retention must not delete anything while enabled=false"
        );

        // Opt-in enabled -> deletes the archived session on the next pass.
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        {
            let mut cfg = state.config.write().await;
            cfg.storage.retention.enabled = true;
        }
        state.run_maintenance_pass().await;
        assert!(store.get_session(&session.id).unwrap().is_none());
    }
}
