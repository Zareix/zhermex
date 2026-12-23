pub mod apns;
pub mod code;
pub mod config;
pub mod cron;
pub mod exec;
pub mod fs;
pub mod mcp;
pub mod memory;
pub mod notify;
pub mod secrets;
pub mod sessions;
pub mod skills;
pub mod versioning;
pub mod vision;
pub mod web;

use std::collections::BTreeMap;
use std::sync::Arc;

use tokio::sync::RwLock;
use zhermex_core::config::{GlobalConfig, ProfileConfig};
use zhermex_core::profile::{HomeLayout, ProfileLayout};
use zhermex_core::traits::{Tool, ToolDefinition};
use zhermex_storage::{GlobalStore, ProfileStore};

#[derive(Default, Clone)]
pub struct ToolRegistry {
    tools: BTreeMap<String, Arc<dyn Tool>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, tool: Arc<dyn Tool>) {
        let def = tool.definition();
        self.tools.insert(def.name, tool);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.get(name).cloned()
    }

    pub fn definitions(&self) -> Vec<ToolDefinition> {
        self.tools.values().map(|t| t.definition()).collect()
    }
}

/// Builds the full built-in tool registry for a profile run.
#[allow(clippy::too_many_arguments)]
pub fn build_builtin_registry(
    home: HomeLayout,
    layout: ProfileLayout,
    global_cfg: Arc<RwLock<GlobalConfig>>,
    profile_cfg: ProfileConfig,
    store: ProfileStore,
    global_store: Option<GlobalStore>,
    mcp_manager: Option<mcp::McpClientManager>,
    cron_trigger: Option<cron::CronTriggerFn>,
    session_hook: Option<Arc<dyn sessions::SessionLifecycleHook>>,
    secret_runtime: secrets::SecretRuntime,
) -> ToolRegistry {
    let mut reg = ToolRegistry::new();

    // Filesystem
    reg.register(Arc::new(fs::ReadFileTool));
    reg.register(Arc::new(fs::WriteFileTool));
    reg.register(Arc::new(fs::PatchFileTool));
    reg.register(Arc::new(fs::SearchFilesTool));

    // Execution (with run-scoped secret env injection & output redaction)
    reg.register(Arc::new(exec::TerminalTool::with_secret_broker(
        profile_cfg.env.clone(),
        secret_runtime.broker.clone(),
    )));
    reg.register(Arc::new(exec::ExecuteCodeTool::with_secret_broker(
        profile_cfg.env.clone(),
        secret_runtime.broker.clone(),
    )));

    let active_secret_provider = secret_runtime
        .provider
        .as_ref()
        .and_then(|res| res.as_ref().ok().cloned());

    // Secrets: interactive request_secret (always available during chat runs) +
    // persistent vault management when `tools.secrets.provider != none`.
    if secret_runtime.broker.is_some() {
        reg.register(Arc::new(secrets::RequestSecretTool::new(
            secret_runtime.broker.clone(),
            secret_runtime.event_hook,
        )));
    }
    if let Some(provider_res) = secret_runtime.provider {
        reg.register(Arc::new(secrets::SecretManageTool::new(
            provider_res,
            secret_runtime.broker,
        )));
    }

    // Memory & Soul
    let memory_store = Arc::new(memory::MarkdownMemoryStore::new(layout.clone()));
    reg.register(Arc::new(memory::MemoryReadTool::new(memory_store.clone())));
    reg.register(Arc::new(memory::MemoryWriteTool::new(
        memory_store,
        store.clone(),
    )));

    // Skills
    reg.register(Arc::new(skills::SkillViewTool::new(layout.clone())));
    reg.register(Arc::new(skills::SkillManageTool::new(
        layout.clone(),
        store.clone(),
    )));

    // Session history, FTS5 search & thread management
    reg.register(Arc::new(sessions::SessionSearchTool::new(store.clone())));
    reg.register(Arc::new(sessions::SessionReadTool::new(store.clone())));
    reg.register(Arc::new(sessions::SessionManageTool::new(
        store.clone(),
        session_hook,
        Some(layout.uploads_dir()),
    )));

    // Crons
    reg.register(Arc::new(cron::CronManageTool::new(
        layout.slug().to_string(),
        store.clone(),
        cron_trigger,
    )));

    // Code orchestration
    reg.register(Arc::new(code::tool::CodeIssuesTool::new(
        layout.clone(),
        global_cfg.clone(),
        store.clone(),
        active_secret_provider.clone(),
    )));

    // MCP hot-reload
    if let Some(mcp_mgr) = mcp_manager {
        reg.register(Arc::new(mcp::McpReloadTool::with_store(
            layout.clone(),
            mcp_mgr,
            store,
        )));
    }

    // Self-config
    reg.register(Arc::new(config::ConfigReadTool::new(
        home.clone(),
        layout.clone(),
        global_cfg.clone(),
    )));
    reg.register(Arc::new(config::ConfigPatchTool::new(
        home,
        layout,
        global_cfg.clone(),
    )));

    // Vision, Web & Notifications
    if let Some(web_fetch) =
        web::WebFetchTool::from_config(&profile_cfg.tools.web_fetch, profile_cfg.env.clone())
    {
        reg.register(Arc::new(web_fetch));
    }
    if let Some(web_search) =
        web::WebSearchTool::from_config(&profile_cfg.tools.web_search, profile_cfg.env.clone())
    {
        reg.register(Arc::new(web_search));
    }
    reg.register(Arc::new(vision::VisionAnalyzeTool::new(
        global_cfg.clone(),
        profile_cfg.clone(),
    )));
    reg.register(Arc::new(
        notify::NotifyTool::new(
            global_cfg,
            profile_cfg.notifications.default_notifier.clone(),
            global_store,
        )
        .with_secret_provider(active_secret_provider),
    ));

    reg
}
