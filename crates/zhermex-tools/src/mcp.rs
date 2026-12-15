use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use futures::future::join_all;
use rmcp::ServiceExt;
use rmcp::model::CallToolRequestParams;
use rmcp::service::{Peer, RoleClient, RunningService};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::child_process::TokioChildProcess;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tokio::process::Command;
use tokio::sync::{Mutex, RwLock};
use utoipa::ToSchema;
use zhermex_core::config::{McpServerConfig, McpTransport, ProfileConfig, interpolate_env};
use zhermex_core::profile::ProfileLayout;
use zhermex_core::traits::{Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};

const MCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const MCP_CALL_TIMEOUT: Duration = Duration::from_secs(120);
/// Failed connects are retried after this cooldown instead of being cached forever.
const MCP_ERROR_RETRY_COOLDOWN: Duration = Duration::from_secs(30);
/// Graceful-cancel timeout: rmcp's EOF wait is 3s + SIGTERM wait is 3s.
const MCP_CANCEL_TIMEOUT: Duration = Duration::from_secs(7);
const MAX_MCP_OUTPUT_BYTES: usize = 128 * 1024;

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct McpToolInfo {
    pub name: String,
    pub full_name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct McpServerStatus {
    pub name: String,
    pub transport: McpTransport,
    pub enabled: bool,
    pub connected: bool,
    pub tools: Vec<McpToolInfo>,
    pub error: Option<String>,
}

/// On-disk schema for one server's discovered tools, keyed by server name in
/// `.mcp-tool-cache.json`. Only the hashed `config_fingerprint` is stored, so
/// no env vars or secrets ever reach disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedServerSchemas {
    config_fingerprint: String,
    tools: Vec<CachedToolSchema>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedToolSchema {
    info: McpToolInfo,
    input_schema: Value,
}

struct ConnectedMcpServer {
    _service: RunningService<RoleClient, ()>,
    peer: Peer<RoleClient>,
    tools: Vec<(McpToolInfo, Value)>,
    /// Epoch seconds of the last use, for idle-TTL eviction.
    last_used: Arc<AtomicU64>,
}

struct ServerEntry {
    config_fingerprint: String,
    transport: McpTransport,
    enabled: bool,
    connection: Option<ConnectedMcpServer>,
    error: Option<String>,
    /// When `error` was recorded; lets transient failures retry after a cooldown.
    error_at: Option<Instant>,
    connecting: bool,
    /// Last discovered tool schemas, kept in standby after disconnect/reap so
    /// tools stay usable with zero spawned processes.
    cached_tools: Option<Vec<(McpToolInfo, Value)>>,
    server_config: Option<McpServerConfig>,
    profile_env: BTreeMap<String, String>,
    /// Single-flight guard: concurrent lazy spawns for one server connect once.
    connect_lock: Arc<Mutex<()>>,
}

impl ServerEntry {
    fn new(
        cfg: &McpServerConfig,
        config_fingerprint: String,
        enabled: bool,
        profile_env: &BTreeMap<String, String>,
    ) -> Self {
        Self {
            config_fingerprint,
            transport: cfg.transport.clone(),
            enabled,
            connection: None,
            error: None,
            error_at: None,
            connecting: false,
            cached_tools: None,
            server_config: Some(cfg.clone()),
            profile_env: profile_env.clone(),
            connect_lock: Arc::new(Mutex::new(())),
        }
    }

    fn can_retry(&self) -> bool {
        self.error_at
            .is_none_or(|at| at.elapsed() >= MCP_ERROR_RETRY_COOLDOWN)
    }
}

/// Manages persistent MCP client sessions (`stdio` and `Streamable HTTP`) per profile.
#[derive(Default, Clone)]
pub struct McpClientManager {
    profiles: Arc<RwLock<HashMap<String, BTreeMap<String, ServerEntry>>>>,
    /// In-memory mirror of the on-disk tool-schema cache, per profile.
    schema_cache: Arc<RwLock<HashMap<String, BTreeMap<String, CachedServerSchemas>>>>,
    profiles_dir: Option<PathBuf>,
}

impl McpClientManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Persists discovered tool schemas under `<profiles_dir>/<slug>/.mcp-tool-cache.json`
    /// so a server restart (or `reap_idle`) never pays a cold start for tool listing.
    pub fn with_profiles_dir(profiles_dir: PathBuf) -> Self {
        Self {
            profiles_dir: Some(profiles_dir),
            ..Self::default()
        }
    }

    fn cache_file_path(&self, profile_slug: &str) -> Option<PathBuf> {
        self.profiles_dir
            .as_ref()
            .map(|dir| dir.join(profile_slug).join(".mcp-tool-cache.json"))
    }

    async fn read_disk_cache(&self, profile_slug: &str) -> BTreeMap<String, CachedServerSchemas> {
        let Some(path) = self.cache_file_path(profile_slug) else {
            return BTreeMap::new();
        };
        match tokio::fs::read(&path).await {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(cache) => cache,
                Err(err) => {
                    tracing::warn!(
                        event = "mcp.cache_corrupt",
                        profile = %profile_slug,
                        error = %err,
                        "ignoring corrupt MCP tool cache"
                    );
                    BTreeMap::new()
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(err) => {
                tracing::debug!(
                    event = "mcp.cache_read_failed",
                    profile = %profile_slug,
                    error = %err,
                    "failed to read MCP tool cache"
                );
                BTreeMap::new()
            }
        }
    }

    /// Loads the profile's cache once per process; later calls hit memory.
    async fn disk_cache_for(&self, profile_slug: &str) -> BTreeMap<String, CachedServerSchemas> {
        if let Some(cache) = self.schema_cache.read().await.get(profile_slug) {
            return cache.clone();
        }
        let loaded = self.read_disk_cache(profile_slug).await;
        self.schema_cache
            .write()
            .await
            .insert(profile_slug.to_string(), loaded.clone());
        loaded
    }

    async fn persist_disk_cache(
        &self,
        profile_slug: &str,
        cache: BTreeMap<String, CachedServerSchemas>,
    ) {
        self.schema_cache
            .write()
            .await
            .insert(profile_slug.to_string(), cache.clone());

        let Some(path) = self.cache_file_path(profile_slug) else {
            return;
        };
        let Some(dir) = path.parent() else {
            return;
        };
        if !dir.exists() {
            return;
        }
        let Ok(json) = serde_json::to_vec(&cache) else {
            return;
        };
        let tmp = dir.join(format!(".mcp-tool-cache.json.{}.tmp", uuid::Uuid::new_v4()));
        if let Err(err) = tokio::fs::write(&tmp, &json).await {
            tracing::debug!(error = %err, profile = %profile_slug, "failed to write MCP tool cache");
            return;
        }
        if let Err(err) = tokio::fs::rename(&tmp, &path).await {
            tracing::debug!(error = %err, profile = %profile_slug, "failed to persist MCP tool cache");
            let _ = tokio::fs::remove_file(&tmp).await;
        }
    }

    /// Builds the on-disk representation of the currently cached schemas.
    fn cache_snapshot(
        map: &BTreeMap<String, ServerEntry>,
    ) -> BTreeMap<String, CachedServerSchemas> {
        map.iter()
            .filter_map(|(name, entry)| {
                let tools = entry.cached_tools.as_ref()?;
                Some((
                    name.clone(),
                    CachedServerSchemas {
                        config_fingerprint: entry.config_fingerprint.clone(),
                        tools: tools
                            .iter()
                            .map(|(info, input_schema)| CachedToolSchema {
                                info: info.clone(),
                                input_schema: input_schema.clone(),
                            })
                            .collect(),
                    },
                ))
            })
            .collect()
    }

    async fn flush_cache(&self, profile_slug: &str) {
        let cache = {
            let guard = self.profiles.read().await;
            guard
                .get(profile_slug)
                .map(Self::cache_snapshot)
                .unwrap_or_default()
        };
        self.persist_disk_cache(profile_slug, cache).await;
    }

    /// Ensures configured MCP servers for a profile are connected (reusing healthy sessions
    /// whose configuration has not changed) and returns all discovered tools as `Tool` adapters.
    ///
    /// Servers with a valid cached schema are returned without spawning a process; the
    /// process is spawned lazily by `McpToolAdapter::execute` on the first tool call.
    pub async fn tools_for_profile(
        &self,
        profile_slug: &str,
        servers: &BTreeMap<String, McpServerConfig>,
        profile_env: &BTreeMap<String, String>,
    ) -> Vec<Arc<dyn Tool>> {
        self.sync_profile(profile_slug, servers, profile_env, false)
            .await;

        let guard = self.profiles.read().await;
        let Some(map) = guard.get(profile_slug) else {
            return Vec::new();
        };

        let mut adapters: Vec<Arc<dyn Tool>> = Vec::new();
        for (server_name, entry) in map {
            if !entry.enabled {
                continue;
            }
            let tools = entry
                .connection
                .as_ref()
                .map(|conn| conn.tools.as_slice())
                .or(entry.cached_tools.as_deref());
            let Some(tools) = tools else {
                continue;
            };
            let Some(server_config) = entry.server_config.clone() else {
                continue;
            };
            for (info, schema) in tools {
                adapters.push(Arc::new(McpToolAdapter {
                    manager: self.clone(),
                    profile_slug: profile_slug.to_string(),
                    server_name: server_name.clone(),
                    server_config: server_config.clone(),
                    profile_env: entry.profile_env.clone(),
                    remote_name: info.name.clone(),
                    full_name: info.full_name.clone(),
                    description: info.description.clone(),
                    input_schema: schema.clone(),
                }));
            }
        }
        adapters
    }

    /// Connects (or reuses) one MCP server, with single-flight synchronization so
    /// concurrent tool calls spawn at most one process for that server.
    async fn ensure_connected(
        &self,
        profile_slug: &str,
        server_name: &str,
        server_config: &McpServerConfig,
        profile_env: &BTreeMap<String, String>,
    ) -> Result<(Peer<RoleClient>, Arc<AtomicU64>)> {
        // Fast path: an existing healthy connection.
        let connect_lock = {
            let guard = self.profiles.read().await;
            let Some(entry) = guard.get(profile_slug).and_then(|map| map.get(server_name)) else {
                return Err(ZhermexError::Tool(format!(
                    "MCP server '{server_name}' is not configured for profile '{profile_slug}'"
                )));
            };
            if let Some(conn) = &entry.connection
                && !conn._service.is_closed()
            {
                conn.last_used.store(now_epoch(), Ordering::Relaxed);
                return Ok((conn.peer.clone(), conn.last_used.clone()));
            }
            entry.connect_lock.clone()
        };

        let _guard = connect_lock.lock().await;

        // Another concurrent call may have connected it while we waited.
        {
            let guard = self.profiles.read().await;
            if let Some(entry) = guard.get(profile_slug).and_then(|map| map.get(server_name))
                && let Some(conn) = &entry.connection
                && !conn._service.is_closed()
            {
                conn.last_used.store(now_epoch(), Ordering::Relaxed);
                return Ok((conn.peer.clone(), conn.last_used.clone()));
            }
        }

        let started = Instant::now();
        let conn = tokio::time::timeout(
            MCP_CONNECT_TIMEOUT,
            connect_mcp_server(server_name, server_config, profile_env),
        )
        .await
        .map_err(|_| {
            ZhermexError::Tool(format!(
                "timed out after {}s connecting to MCP server '{server_name}'",
                MCP_CONNECT_TIMEOUT.as_secs()
            ))
        })??;

        let peer = conn.peer.clone();
        let last_used = conn.last_used.clone();
        let tools = conn.tools.clone();

        let cache = {
            let mut guard = self.profiles.write().await;
            let Some(entry) = guard
                .get_mut(profile_slug)
                .and_then(|map| map.get_mut(server_name))
            else {
                // Config changed or server removed while connecting.
                let _ = tokio::time::timeout(MCP_CANCEL_TIMEOUT, conn._service.cancel()).await;
                return Err(ZhermexError::Tool(format!(
                    "MCP server '{server_name}' was removed while connecting"
                )));
            };
            entry.connection = Some(conn);
            entry.cached_tools = Some(tools.clone());
            entry.error = None;
            entry.error_at = None;
            entry.connecting = false;
            entry.server_config = Some(server_config.clone());
            entry.profile_env = profile_env.clone();
            Self::cache_snapshot(
                guard
                    .get(profile_slug)
                    .expect("profile entry exists while connected"),
            )
        };
        self.persist_disk_cache(profile_slug, cache).await;

        tracing::info!(
            event = "mcp.lazy_connected",
            profile = %profile_slug,
            server = %server_name,
            tools_count = tools.len(),
            duration_ms = started.elapsed().as_millis() as u64,
            "mcp.lazy_connected"
        );
        tracing::info!(
            event = "mcp.tool.discovered",
            profile = %profile_slug,
            server = %server_name,
            count = tools.len(),
            "mcp.tool.discovered"
        );

        Ok((peer, last_used))
    }

    /// Disconnects and removes connected servers whose `last_used` is older than
    /// `max_idle`, releasing stdio child processes. Cached tool schemas are kept,
    /// so evicted servers are transparently reconnected on their next tool call.
    pub async fn reap_idle(&self, max_idle: Duration) -> usize {
        let cutoff = now_epoch().saturating_sub(max_idle.as_secs());
        let mut stale: Vec<(String, String, RunningService<RoleClient, ()>)> = Vec::new();
        {
            let mut guard = self.profiles.write().await;
            for (slug, map) in guard.iter_mut() {
                for (name, entry) in map.iter_mut() {
                    let idle = entry
                        .connection
                        .as_ref()
                        .map_or(u64::MAX, |c| c.last_used.load(Ordering::Relaxed));
                    if idle <= cutoff
                        && let Some(conn) = entry.connection.take()
                    {
                        stale.push((slug.clone(), name.clone(), conn._service));
                        entry.error = None;
                        entry.error_at = None;
                        entry.connecting = false;
                    }
                }
            }
        }
        let evicted = stale.len();
        join_all(stale.into_iter().map(|(slug, name, svc)| async move {
            let _ = tokio::time::timeout(MCP_CANCEL_TIMEOUT, svc.cancel()).await;
            tracing::info!(
                event = "mcp.idle_reaped",
                profile = %slug,
                server = %name,
                "mcp.idle_reaped"
            );
        }))
        .await;
        evicted
    }

    /// Gracefully cancels every active MCP service across all profiles, concurrently.
    pub async fn shutdown_all(&self) {
        let mut services: Vec<RunningService<RoleClient, ()>> = Vec::new();
        {
            let mut guard = self.profiles.write().await;
            for map in guard.values_mut() {
                for entry in map.values_mut() {
                    if let Some(conn) = entry.connection.take() {
                        entry.connecting = false;
                        services.push(conn._service);
                    }
                }
            }
        }
        join_all(services.into_iter().map(|svc| async move {
            let _ = tokio::time::timeout(MCP_CANCEL_TIMEOUT, svc.cancel()).await;
        }))
        .await;
    }

    /// Forces full disconnect + reconnect of all configured MCP servers for a profile.
    pub async fn reload_profile(
        &self,
        profile_slug: &str,
        servers: &BTreeMap<String, McpServerConfig>,
        profile_env: &BTreeMap<String, String>,
    ) -> Vec<McpServerStatus> {
        let started = Instant::now();
        self.sync_profile(profile_slug, servers, profile_env, true)
            .await;
        let statuses = self.status_for_profile(profile_slug, servers).await;
        let connected_count = statuses.iter().filter(|s| s.connected).count();
        let failed_count = statuses
            .iter()
            .filter(|s| s.enabled && !s.connected && s.error.is_some())
            .count();
        tracing::info!(
            event = "mcp.reloaded",
            profile = %profile_slug,
            total_servers = statuses.len(),
            connected_count,
            failed_count,
            duration_ms = started.elapsed().as_millis() as u64,
            "mcp.reloaded"
        );
        statuses
    }

    /// Returns current status for every MCP server configured on the profile.
    pub async fn status_for_profile(
        &self,
        profile_slug: &str,
        servers: &BTreeMap<String, McpServerConfig>,
    ) -> Vec<McpServerStatus> {
        let disk = self.disk_cache_for(profile_slug).await;
        let mut guard = self.profiles.write().await;
        if let Some(map) = guard.get_mut(profile_slug) {
            for (name, entry) in map.iter_mut() {
                if entry.cached_tools.is_none()
                    && let Some(cached) = disk.get(name)
                    && cached.config_fingerprint == entry.config_fingerprint
                {
                    entry.cached_tools = Some(
                        cached
                            .tools
                            .iter()
                            .map(|t| (t.info.clone(), t.input_schema.clone()))
                            .collect(),
                    );
                }
            }
        }
        let existing = guard.get(profile_slug);

        servers
            .iter()
            .map(|(name, cfg)| {
                if !cfg.enabled {
                    return McpServerStatus {
                        name: name.clone(),
                        transport: cfg.transport.clone(),
                        enabled: false,
                        connected: false,
                        tools: Vec::new(),
                        error: None,
                    };
                }
                if let Some(entry) = existing.and_then(|m| m.get(name)) {
                    let tools = entry
                        .connection
                        .as_ref()
                        .map(|c| c.tools.as_slice())
                        .or(entry.cached_tools.as_deref())
                        .map(|tools| tools.iter().map(|(info, _)| info.clone()).collect())
                        .unwrap_or_default();
                    McpServerStatus {
                        name: name.clone(),
                        transport: entry.transport.clone(),
                        enabled: entry.enabled,
                        connected: entry.connection.is_some(),
                        tools,
                        error: entry.error.clone(),
                    }
                } else {
                    // No in-memory entry yet (e.g. right after a restart): show the
                    // cached tools from disk so the UI isn't empty until the next turn.
                    let tools = disk
                        .get(name)
                        .map(|cached| {
                            cached
                                .tools
                                .iter()
                                .map(|t| t.info.clone())
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    McpServerStatus {
                        name: name.clone(),
                        transport: cfg.transport.clone(),
                        enabled: true,
                        connected: false,
                        tools,
                        error: None,
                    }
                }
            })
            .collect()
    }

    async fn sync_profile(
        &self,
        profile_slug: &str,
        servers: &BTreeMap<String, McpServerConfig>,
        profile_env: &BTreeMap<String, String>,
        force_reload: bool,
    ) {
        let disk = self.disk_cache_for(profile_slug).await;
        let mut to_connect: Vec<(String, McpServerConfig, String, BTreeMap<String, String>)> =
            Vec::new();
        let mut stale_services: Vec<(String, RunningService<RoleClient, ()>)> = Vec::new();
        let mut cache_dirty = false;

        {
            let mut guard = self.profiles.write().await;
            let map = guard.entry(profile_slug.to_string()).or_default();

            // Remove entries no longer present in config or forced to reload
            let removed_keys: Vec<String> = map
                .keys()
                .filter(|k| force_reload || !servers.contains_key(*k))
                .cloned()
                .collect();
            for key in removed_keys {
                cache_dirty = true;
                if let Some(mut entry) = map.remove(&key)
                    && let Some(conn) = entry.connection.take()
                {
                    stale_services.push((key, conn._service));
                }
            }

            for (name, cfg) in servers {
                let fp = config_fingerprint(cfg, profile_env);
                if !cfg.enabled {
                    cache_dirty = true;
                    if let Some(mut old) = map.remove(name)
                        && let Some(conn) = old.connection.take()
                    {
                        stale_services.push((name.clone(), conn._service));
                    }
                    map.insert(name.clone(), ServerEntry::new(cfg, fp, false, profile_env));
                    continue;
                }

                let Some(entry) = map.get_mut(name) else {
                    // New server: reuse a matching on-disk schema instead of spawning
                    // (unless this is an explicit reload, which rediscovers everything).
                    let cached = if force_reload {
                        None
                    } else {
                        disk.get(name)
                            .filter(|cached| cached.config_fingerprint == fp)
                            .map(|cached| {
                                cached
                                    .tools
                                    .iter()
                                    .map(|t| (t.info.clone(), t.input_schema.clone()))
                                    .collect::<Vec<_>>()
                            })
                    };
                    let mut entry = ServerEntry::new(cfg, fp.clone(), true, profile_env);
                    entry.cached_tools = cached;
                    if entry.cached_tools.is_none() {
                        entry.connecting = true;
                        to_connect.push((name.clone(), cfg.clone(), fp, profile_env.clone()));
                    }
                    cache_dirty = true;
                    map.insert(name.clone(), entry);
                    continue;
                };

                let fingerprint_changed = entry.config_fingerprint != fp;
                entry.transport = cfg.transport.clone();
                entry.server_config = Some(cfg.clone());
                entry.profile_env = profile_env.clone();
                entry.enabled = true;

                if fingerprint_changed {
                    // Config (or env) changed: stale schemas must be rediscovered.
                    cache_dirty = true;
                    entry.cached_tools = None;
                    if let Some(conn) = entry.connection.take() {
                        stale_services.push((name.clone(), conn._service));
                    }
                }

                // A crashed/closed connection is dropped, but cached schemas stay
                // usable; the next tool call lazily reconnects.
                if entry
                    .connection
                    .as_ref()
                    .is_some_and(|c| c._service.is_closed())
                    && let Some(conn) = entry.connection.take()
                {
                    stale_services.push((name.clone(), conn._service));
                }

                if entry.cached_tools.is_none() && !entry.connecting && entry.can_retry() {
                    entry.connecting = true;
                    entry.config_fingerprint = fp.clone();
                    to_connect.push((name.clone(), cfg.clone(), fp, profile_env.clone()));
                }
            }
        }

        // Shut down stale connections outside the lock, concurrently.
        join_all(
            stale_services
                .into_iter()
                .map(|(server_name, svc)| async move {
                    let _ = tokio::time::timeout(MCP_CANCEL_TIMEOUT, svc.cancel()).await;
                    tracing::info!(
                        event = "mcp.disconnected",
                        profile = %profile_slug,
                        server = %server_name,
                        "mcp.disconnected"
                    );
                }),
        )
        .await;

        if to_connect.is_empty() {
            if cache_dirty {
                self.flush_cache(profile_slug).await;
            }
            return;
        }

        // Connect each needed server outside the lock, concurrently.
        let results = join_all(
            to_connect
                .into_iter()
                .map(|(name, cfg, fp, env)| connect_or_fail(profile_slug, name, cfg, fp, env)),
        )
        .await;

        {
            let mut guard = self.profiles.write().await;
            let map = guard.entry(profile_slug.to_string()).or_default();
            for (name, entry) in results {
                map.insert(name, entry);
            }
        }
        // A discovery ran: refresh the persisted schema cache.
        self.flush_cache(profile_slug).await;
    }
}

/// Connects one MCP server (bounded by `MCP_CONNECT_TIMEOUT`) and returns its
/// final `ServerEntry`, recording `error_at` so transient failures retry after
/// the cooldown instead of being cached forever.
async fn connect_or_fail(
    profile_slug: &str,
    name: String,
    cfg: McpServerConfig,
    fp: String,
    profile_env: BTreeMap<String, String>,
) -> (String, ServerEntry) {
    let connect_started = Instant::now();
    let transport_label = match cfg.transport {
        McpTransport::Stdio => "stdio",
        McpTransport::StreamableHttp => "streamable_http",
    };
    let entry = match tokio::time::timeout(
        MCP_CONNECT_TIMEOUT,
        connect_mcp_server(&name, &cfg, &profile_env),
    )
    .await
    {
        Ok(Ok(conn)) => {
            tracing::info!(
                event = "mcp.connected",
                profile = %profile_slug,
                server = %name,
                transport = transport_label,
                tools_count = conn.tools.len(),
                duration_ms = connect_started.elapsed().as_millis() as u64,
                "mcp.connected"
            );
            tracing::info!(
                event = "mcp.tool.discovered",
                profile = %profile_slug,
                server = %name,
                count = conn.tools.len(),
                "mcp.tool.discovered"
            );
            let mut entry = ServerEntry::new(&cfg, fp, true, &profile_env);
            entry.cached_tools = Some(conn.tools.clone());
            entry.connection = Some(conn);
            entry
        }
        Ok(Err(err)) => {
            tracing::warn!(
                event = "mcp.reload_failed",
                profile = %profile_slug,
                server = %name,
                transport = transport_label,
                duration_ms = connect_started.elapsed().as_millis() as u64,
                error_class = "connect_failed",
                error = %err,
                "mcp.reload_failed"
            );
            let mut entry = ServerEntry::new(&cfg, fp, true, &profile_env);
            entry.error = Some(err.to_string());
            entry.error_at = Some(Instant::now());
            entry
        }
        Err(_) => {
            let msg = format!(
                "timed out after {}s connecting to MCP server '{name}'",
                MCP_CONNECT_TIMEOUT.as_secs()
            );
            tracing::warn!(
                event = "mcp.reload_failed",
                profile = %profile_slug,
                server = %name,
                transport = transport_label,
                duration_ms = connect_started.elapsed().as_millis() as u64,
                error_class = "connect_timeout",
                error = %msg,
                "mcp.reload_failed"
            );
            let mut entry = ServerEntry::new(&cfg, fp, true, &profile_env);
            entry.error = Some(msg);
            entry.error_at = Some(Instant::now());
            entry
        }
    };
    (name, entry)
}

async fn connect_mcp_server(
    server_name: &str,
    cfg: &McpServerConfig,
    profile_env: &BTreeMap<String, String>,
) -> Result<ConnectedMcpServer> {
    let service: RunningService<RoleClient, ()> = match cfg.transport {
        McpTransport::Stdio => {
            let cmd_str = cfg.command.as_deref().map(str::trim).unwrap_or("");
            if cmd_str.is_empty() {
                return Err(ZhermexError::Config(format!(
                    "MCP server '{server_name}' (stdio) requires a non-empty 'command'"
                )));
            }
            let mut cmd = Command::new(cmd_str);
            cmd.args(&cfg.args);
            // Own process group so a future group-kill can't take down Zhermex.
            #[cfg(unix)]
            cmd.process_group(0);
            for (k, v) in profile_env {
                cmd.env(k, interpolate_env(v));
            }
            for (k, v) in &cfg.env {
                cmd.env(k, interpolate_env(v));
            }
            // Redirect child stderr away from Zhermex's own NDJSON logs.
            let transport = TokioChildProcess::builder(cmd)
                .stderr(Stdio::null())
                .spawn()
                .map(|(transport, _)| transport)
                .map_err(|e| {
                    ZhermexError::Tool(format!(
                        "failed to spawn MCP stdio process '{cmd_str}': {e}"
                    ))
                })?;
            ().serve(transport)
                .await
                .map_err(|e| ZhermexError::Tool(format!("MCP stdio handshake failed: {e}")))?
        }
        McpTransport::StreamableHttp => {
            let raw_url = cfg.url.as_deref().map(str::trim).unwrap_or("");
            if raw_url.is_empty() {
                return Err(ZhermexError::Config(format!(
                    "MCP server '{server_name}' (streamable_http) requires a non-empty 'url'"
                )));
            }
            let url = interpolate_env(raw_url);
            let mut config = StreamableHttpClientTransportConfig::with_uri(url);
            if !cfg.headers.is_empty() {
                let mut custom_headers = HashMap::new();
                for (k, raw_v) in &cfg.headers {
                    let v = interpolate_env(raw_v);
                    if v.is_empty() {
                        continue;
                    }
                    let name =
                        reqwest::header::HeaderName::from_bytes(k.as_bytes()).map_err(|e| {
                            ZhermexError::Config(format!("invalid MCP header name '{k}': {e}"))
                        })?;
                    let value = reqwest::header::HeaderValue::from_str(&v).map_err(|e| {
                        ZhermexError::Config(format!("invalid MCP header value for '{k}': {e}"))
                    })?;
                    custom_headers.insert(name, value);
                }
                if !custom_headers.is_empty() {
                    config = config.custom_headers(custom_headers);
                }
            }
            let transport = StreamableHttpClientTransport::from_config(config);
            ().serve(transport).await.map_err(|e| {
                ZhermexError::Tool(format!("MCP Streamable HTTP handshake failed: {e}"))
            })?
        }
    };

    let peer = service.peer().clone();
    let remote_tools = peer
        .list_all_tools()
        .await
        .map_err(|e| ZhermexError::Tool(format!("MCP tools/list failed: {e}")))?;

    let prefix = sanitize_identifier(server_name);
    let mut tools = Vec::with_capacity(remote_tools.len());
    for tool in remote_tools {
        let remote_name = tool.name.to_string();
        let full_name = format!("mcp__{prefix}__{}", sanitize_identifier(&remote_name));
        let description = tool
            .description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|d| format!("[MCP:{server_name}] {d}"))
            .unwrap_or_else(|| format!("[MCP:{server_name}] {remote_name}"));
        let schema = Value::Object(tool.input_schema.as_ref().clone());
        tools.push((
            McpToolInfo {
                name: remote_name,
                full_name,
                description,
            },
            schema,
        ));
    }

    Ok(ConnectedMcpServer {
        _service: service,
        peer,
        tools,
        last_used: Arc::new(AtomicU64::new(now_epoch())),
    })
}

fn sanitize_identifier(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "tool".to_string()
    } else {
        out
    }
}

/// SHA-256 of the serialized config + profile env, so the persisted cache never
/// contains `${VAR}` values, resolved secrets, command lines or header tokens.
fn config_fingerprint(cfg: &McpServerConfig, profile_env: &BTreeMap<String, String>) -> String {
    let serialized = serde_json::to_string(&(cfg, profile_env)).unwrap_or_default();
    hex::encode(Sha256::digest(serialized.as_bytes()))
}

struct McpToolAdapter {
    manager: McpClientManager,
    profile_slug: String,
    server_name: String,
    server_config: McpServerConfig,
    profile_env: BTreeMap<String, String>,
    remote_name: String,
    full_name: String,
    description: String,
    input_schema: Value,
}

#[async_trait]
impl Tool for McpToolAdapter {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: self.full_name.clone(),
            description: self.description.clone(),
            parameters: self.input_schema.clone(),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let args_map: Option<Map<String, Value>> = match args {
            Value::Object(map) => Some(map),
            Value::Null => None,
            other => {
                let mut m = Map::new();
                m.insert("input".to_string(), other);
                Some(m)
            }
        };

        // Lazy spawn: the first call on a cached-but-disconnected server connects it,
        // cancellable so a cancelled turn doesn't wait on a slow MCP handshake.
        let (peer, last_used) = tokio::select! {
            _ = ctx.cancel.cancelled() => {
                return Ok(ToolOutput {
                    content: format!("[MCP:{} tool '{}' cancelled]", self.server_name, self.remote_name),
                    is_error: true,
                });
            }
            res = self.manager.ensure_connected(
                &self.profile_slug,
                &self.server_name,
                &self.server_config,
                &self.profile_env,
            ) => match res {
                Ok(conn) => conn,
                Err(err) => {
                    return Ok(ToolOutput {
                        content: format!(
                            "MCP tool '{}.{}' unavailable: {err}",
                            self.server_name, self.remote_name
                        ),
                        is_error: true,
                    });
                }
            },
        };
        last_used.store(now_epoch(), Ordering::Relaxed);

        let mut params = CallToolRequestParams::new(self.remote_name.clone());
        if let Some(map) = args_map {
            params = params.with_arguments(map);
        }

        let call_fut = peer.call_tool(params);
        let outcome = tokio::select! {
            _ = ctx.cancel.cancelled() => {
                return Ok(ToolOutput {
                    content: format!("[MCP:{} tool '{}' cancelled]", self.server_name, self.remote_name),
                    is_error: true,
                });
            }
            res = tokio::time::timeout(MCP_CALL_TIMEOUT, call_fut) => res,
        };
        last_used.store(now_epoch(), Ordering::Relaxed);

        let result = match outcome {
            Ok(Ok(r)) => r,
            Ok(Err(err)) => {
                return Ok(ToolOutput {
                    content: format!(
                        "MCP tool '{}.{}' failed: {err}",
                        self.server_name, self.remote_name
                    ),
                    is_error: true,
                });
            }
            Err(_) => {
                return Ok(ToolOutput {
                    content: format!(
                        "MCP tool '{}.{}' timed out after {}s",
                        self.server_name,
                        self.remote_name,
                        MCP_CALL_TIMEOUT.as_secs()
                    ),
                    is_error: true,
                });
            }
        };

        let mut parts = Vec::new();
        for block in &result.content {
            if let Some(txt) = block.as_text() {
                parts.push(txt.text.clone());
            } else if let Ok(json_str) = serde_json::to_string_pretty(block) {
                parts.push(json_str);
            }
        }
        if parts.is_empty()
            && let Some(structured) = &result.structured_content
            && let Ok(pretty) = serde_json::to_string_pretty(structured)
        {
            parts.push(pretty);
        }

        let mut content = if parts.is_empty() {
            "(empty MCP tool response)".to_string()
        } else {
            parts.join("\n")
        };
        if content.len() > MAX_MCP_OUTPUT_BYTES {
            let cut = crate::exec::char_boundary(&content, MAX_MCP_OUTPUT_BYTES);
            content.truncate(cut);
            content.push_str("\n... [MCP output truncated at 128 KiB]");
        }

        Ok(ToolOutput {
            content,
            is_error: result.is_error.unwrap_or(false),
        })
    }
}

/// Agent tool to hot-reload MCP servers after editing `profile.yaml`.
pub struct McpReloadTool {
    layout: ProfileLayout,
    manager: McpClientManager,
    store: Option<zhermex_storage::ProfileStore>,
}

impl McpReloadTool {
    pub fn new(layout: ProfileLayout, manager: McpClientManager) -> Self {
        Self {
            layout,
            manager,
            store: None,
        }
    }

    pub fn with_store(
        layout: ProfileLayout,
        manager: McpClientManager,
        store: zhermex_storage::ProfileStore,
    ) -> Self {
        Self {
            layout,
            manager,
            store: Some(store),
        }
    }
}

#[async_trait]
impl Tool for McpReloadTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "mcp_reload".to_string(),
            description: "Reconnect all MCP servers configured in profile.yaml and refresh their discovered tools.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {}
            }),
        }
    }

    async fn execute(&self, _ctx: &ToolContext, _args: Value) -> Result<ToolOutput> {
        let raw_cfg = ProfileConfig::load_or_create(&self.layout.config_path())?;
        let provider = self.store.as_ref().and_then(|store| {
            crate::secrets::build_secret_provider(&raw_cfg.tools.secrets, store)
                .ok()
                .flatten()
        });
        let cfg =
            crate::secrets::resolve_profile_config_secrets(provider.as_deref(), &raw_cfg).await;
        let statuses = self
            .manager
            .reload_profile(self.layout.slug(), &cfg.mcp_servers, &cfg.env)
            .await;
        let rendered = serde_json::to_string_pretty(&statuses).unwrap_or_else(|_| "[]".to_string());
        Ok(ToolOutput {
            content: rendered,
            is_error: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use tokio_util::sync::CancellationToken;

    #[tokio::test]
    async fn stdio_mcp_server_discovers_and_executes_tool() {
        let dir = tempdir().unwrap();
        let script = r#"
import json, sys

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    if method == "initialize":
        resp = {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "demo-mcp", "version": "0.1.0"}
            }
        }
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()
    elif method == "notifications/initialized":
        continue
    elif method == "tools/list":
        resp = {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "tools": [{
                    "name": "ping",
                    "description": "Echo a greeting",
                    "inputSchema": {
                        "type": "object",
                        "properties": {"who": {"type": "string"}},
                        "required": ["who"]
                    }
                }]
            }
        }
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()
    elif method == "tools/call":
        who = msg["params"].get("arguments", {}).get("who", "world")
        resp = {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "content": [{"type": "text", "text": f"pong {who}"}],
                "isError": False
            }
        }
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()
"#;
        let script_path = dir.path().join("mock_mcp.py");
        std::fs::write(&script_path, script).unwrap();

        let mut servers = BTreeMap::new();
        servers.insert(
            "demo".to_string(),
            McpServerConfig {
                transport: McpTransport::Stdio,
                command: Some("python3".to_string()),
                args: vec![script_path.to_string_lossy().to_string()],
                url: None,
                headers: BTreeMap::new(),
                env: BTreeMap::new(),
                enabled: true,
            },
        );

        let manager = McpClientManager::new();
        let tools = manager
            .tools_for_profile("default", &servers, &BTreeMap::new())
            .await;
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].definition().name, "mcp__demo__ping");

        let ctx = ToolContext {
            profile_slug: "default".to_string(),
            workspace_dir: dir.path().to_path_buf(),
            session_id: None,
            run_id: None,
            request_id: None,
            user_id: None,
            cancel: CancellationToken::new(),
            on_output: None,
        };
        let out = tools[0]
            .execute(&ctx, json!({"who": "zhermex"}))
            .await
            .unwrap();
        assert!(!out.is_error);
        assert_eq!(out.content, "pong zhermex");

        let statuses = manager.status_for_profile("default", &servers).await;
        assert_eq!(statuses.len(), 1);
        assert!(statuses[0].connected);
        assert_eq!(statuses[0].tools.len(), 1);
    }

    fn mock_script(huge_reply: bool) -> String {
        let huge = if huge_reply {
            "who = msg['params'].get('arguments', {}).get('who', 'world')\n        text = 'pong ' + who + ' ' + ('x' * 200000)\n"
        } else {
            "who = msg['params'].get('arguments', {}).get('who', 'world')\n        text = 'pong ' + who\n"
        };
        format!(
            r#"
import json, sys

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    if method == "initialize":
        resp = {{
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {{
                "protocolVersion": "2024-11-05",
                "capabilities": {{"tools": {{}}}},
                "serverInfo": {{"name": "demo-mcp", "version": "0.1.0"}}
            }}
        }}
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()
    elif method == "notifications/initialized":
        continue
    elif method == "tools/list":
        resp = {{
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {{
                "tools": [{{
                    "name": "ping",
                    "description": "Echo a greeting",
                    "inputSchema": {{
                        "type": "object",
                        "properties": {{"who": {{"type": "string"}}}}
                    }}
                }}]
            }}
        }}
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()
    elif method == "tools/call":
        {huge}        resp = {{
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {{
                "content": [{{"type": "text", "text": text}}],
                "isError": False
            }}
        }}
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()
"#
        )
    }

    fn demo_server(script_path: &std::path::Path) -> BTreeMap<String, McpServerConfig> {
        let mut servers = BTreeMap::new();
        servers.insert(
            "demo".to_string(),
            McpServerConfig {
                transport: McpTransport::Stdio,
                command: Some("python3".to_string()),
                args: vec![script_path.to_string_lossy().to_string()],
                url: None,
                headers: BTreeMap::new(),
                env: BTreeMap::new(),
                enabled: true,
            },
        );
        servers
    }

    #[tokio::test]
    async fn mcp_output_is_truncated_at_cap() {
        let dir = tempdir().unwrap();
        let script_path = dir.path().join("mock_mcp_huge.py");
        std::fs::write(&script_path, mock_script(true)).unwrap();
        let servers = demo_server(&script_path);

        let manager = McpClientManager::new();
        let tools = manager
            .tools_for_profile("default", &servers, &BTreeMap::new())
            .await;
        assert_eq!(tools.len(), 1);

        let ctx = ToolContext {
            profile_slug: "default".to_string(),
            workspace_dir: dir.path().to_path_buf(),
            session_id: None,
            run_id: None,
            request_id: None,
            user_id: None,
            cancel: CancellationToken::new(),
            on_output: None,
        };
        let out = tools[0].execute(&ctx, json!({})).await.unwrap();
        assert!(!out.is_error);
        assert!(out.content.contains("[MCP output truncated at 128 KiB]"));
        assert!(out.content.len() < MAX_MCP_OUTPUT_BYTES + 100);

        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn reap_idle_preserves_cached_tools_and_reconnects_lazily() {
        let dir = tempdir().unwrap();
        let script_path = dir.path().join("mock_mcp_reap.py");
        std::fs::write(&script_path, mock_script(false)).unwrap();
        let servers = demo_server(&script_path);

        let manager = McpClientManager::new();
        let tools = manager
            .tools_for_profile("default", &servers, &BTreeMap::new())
            .await;
        assert_eq!(tools.len(), 1);
        assert!(manager.status_for_profile("default", &servers).await[0].connected);

        // max_idle = 0 evicts the process but keeps the cached schema.
        assert_eq!(manager.reap_idle(Duration::from_secs(0)).await, 1);
        let statuses = manager.status_for_profile("default", &servers).await;
        assert!(statuses.len() == 1 && !statuses[0].connected);
        assert_eq!(statuses[0].tools.len(), 1);

        // Next turn returns adapters from cache with zero spawned processes.
        let tools = manager
            .tools_for_profile("default", &servers, &BTreeMap::new())
            .await;
        assert_eq!(tools.len(), 1);
        assert!(!manager.status_for_profile("default", &servers).await[0].connected);

        // The process is spawned lazily on the first tool call.
        let ctx = ToolContext {
            profile_slug: "default".to_string(),
            workspace_dir: dir.path().to_path_buf(),
            session_id: None,
            run_id: None,
            request_id: None,
            user_id: None,
            cancel: CancellationToken::new(),
            on_output: None,
        };
        let out = tools[0]
            .execute(&ctx, json!({"who": "lazy"}))
            .await
            .unwrap();
        assert_eq!(out.content, "pong lazy");
        assert!(manager.status_for_profile("default", &servers).await[0].connected);

        // Freshly used servers are not evicted by a large max_idle.
        assert_eq!(manager.reap_idle(Duration::from_secs(3600)).await, 0);

        manager.shutdown_all().await;
    }

    fn seeded_profiles_dir(dir: &tempfile::TempDir) -> PathBuf {
        let profiles_dir = dir.path().join("profiles");
        std::fs::create_dir_all(profiles_dir.join("default")).unwrap();
        profiles_dir
    }

    fn test_ctx(dir: &tempfile::TempDir) -> ToolContext {
        ToolContext {
            profile_slug: "default".to_string(),
            workspace_dir: dir.path().to_path_buf(),
            session_id: None,
            run_id: None,
            request_id: None,
            user_id: None,
            cancel: CancellationToken::new(),
            on_output: None,
        }
    }

    #[tokio::test]
    async fn disk_cache_persists_hashed_fingerprint_without_secrets() {
        let dir = tempdir().unwrap();
        let script_path = dir.path().join("mock_mcp_cache.py");
        std::fs::write(&script_path, mock_script(false)).unwrap();
        let profiles_dir = seeded_profiles_dir(&dir);

        let mut servers = demo_server(&script_path);
        servers.get_mut("demo").unwrap().env.insert(
            "SECRET_TOKEN".to_string(),
            "sk-super-secret-value".to_string(),
        );
        let mut env = BTreeMap::new();
        env.insert(
            "PROFILE_SECRET".to_string(),
            "profile-secret-value".to_string(),
        );

        let manager = McpClientManager::with_profiles_dir(profiles_dir.clone());
        let tools = manager.tools_for_profile("default", &servers, &env).await;
        assert_eq!(tools.len(), 1);
        assert!(manager.status_for_profile("default", &servers).await[0].connected);

        let cache_path = profiles_dir.join("default/.mcp-tool-cache.json");
        let raw = std::fs::read_to_string(&cache_path).unwrap();
        // No secret, env value or command line may reach the cache file.
        assert!(!raw.contains("sk-super-secret-value"));
        assert!(!raw.contains("profile-secret-value"));
        assert!(!raw.contains("mock_mcp_cache.py"));
        assert!(!raw.contains("SECRET_TOKEN"));

        let cache: BTreeMap<String, CachedServerSchemas> = serde_json::from_str(&raw).unwrap();
        let fingerprint = &cache["demo"].config_fingerprint;
        assert_eq!(fingerprint.len(), 64);
        assert!(fingerprint.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(cache["demo"].tools.len(), 1);
        assert_eq!(cache["demo"].tools[0].info.full_name, "mcp__demo__ping");

        manager.shutdown_all().await;

        // Restart: cached schemas hydrate with zero spawned processes.
        let manager = McpClientManager::with_profiles_dir(profiles_dir);
        let tools = manager.tools_for_profile("default", &servers, &env).await;
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].definition().name, "mcp__demo__ping");
        let statuses = manager.status_for_profile("default", &servers).await;
        assert!(!statuses[0].connected);
        assert_eq!(statuses[0].tools.len(), 1);

        // Only the first tool call spawns the MCP process.
        let out = tools[0]
            .execute(&test_ctx(&dir), json!({"who": "disk"}))
            .await
            .unwrap();
        assert!(!out.is_error);
        assert_eq!(out.content, "pong disk");
        assert!(manager.status_for_profile("default", &servers).await[0].connected);

        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn config_change_invalidates_cached_schemas() {
        let dir = tempdir().unwrap();
        let script_path = dir.path().join("mock_mcp_fingerprint.py");
        std::fs::write(&script_path, mock_script(false)).unwrap();
        let profiles_dir = seeded_profiles_dir(&dir);
        let servers = demo_server(&script_path);

        let manager = McpClientManager::with_profiles_dir(profiles_dir.clone());
        let tools = manager
            .tools_for_profile("default", &servers, &BTreeMap::new())
            .await;
        assert_eq!(tools.len(), 1);
        manager.shutdown_all().await;

        // Unchanged config after restart: cached, standby, no spawn.
        let manager = McpClientManager::with_profiles_dir(profiles_dir);
        let tools = manager
            .tools_for_profile("default", &servers, &BTreeMap::new())
            .await;
        assert_eq!(tools.len(), 1);
        assert!(!manager.status_for_profile("default", &servers).await[0].connected);

        // Changed config (fingerprint mismatch): schemas are rediscovered eagerly.
        let mut changed = demo_server(&script_path);
        changed
            .get_mut("demo")
            .unwrap()
            .env
            .insert("CHANGED".to_string(), "1".to_string());
        let tools = manager
            .tools_for_profile("default", &changed, &BTreeMap::new())
            .await;
        assert_eq!(tools.len(), 1);
        assert!(manager.status_for_profile("default", &changed).await[0].connected);

        manager.shutdown_all().await;
    }
}
