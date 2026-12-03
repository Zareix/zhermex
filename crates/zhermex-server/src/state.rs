use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use tokio::sync::RwLock;
use zhermex_core::traits::LlmProvider;
use zhermex_core::{GlobalConfig, HomeLayout, Result};
use zhermex_storage::{GlobalStore, ProfileStore, UserRole};
use zhermex_tools::mcp::McpClientManager;

use crate::crons::CronEngine;
use crate::runs::RunManager;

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
    provider_override: Option<Arc<dyn LlmProvider>>,
}

impl AppState {
    pub fn init(home: HomeLayout) -> Result<Self> {
        let config = home.ensure_initialized()?;
        let global_store = GlobalStore::open(&home.global_db_path())?;

        let state = Self {
            home,
            config: Arc::new(RwLock::new(config)),
            global_store,
            run_manager: RunManager::new(),
            mcp_manager: McpClientManager::new(),
            cron_engine: CronEngine::new(),
            started_at: Instant::now(),
            profile_stores: Arc::new(RwLock::new(HashMap::new())),
            provider_override: None,
        };

        state.bootstrap_admin_from_env()?;
        Ok(state)
    }

    pub fn with_provider_override(mut self, provider: Arc<dyn LlmProvider>) -> Self {
        self.provider_override = Some(provider);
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
        ProfileStore::open(&layout.state_db_path())
    }

    pub async fn profile_store(&self, slug: &str) -> Result<ProfileStore> {
        if let Some(existing) = self.profile_stores.read().await.get(slug).cloned() {
            return Ok(existing);
        }

        let store = self.ensure_profile_on_disk(slug)?;
        self.profile_stores
            .write()
            .await
            .insert(slug.to_string(), store.clone());
        Ok(store)
    }
}
