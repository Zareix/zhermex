use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use rmcp::ServiceExt;
use rmcp::model::CallToolRequestParams;
use rmcp::service::{Peer, RoleClient, RunningService};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::child_process::TokioChildProcess;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::process::Command;
use tokio::sync::RwLock;
use utoipa::ToSchema;
use zhermex_core::config::{McpServerConfig, McpTransport, ProfileConfig, interpolate_env};
use zhermex_core::profile::ProfileLayout;
use zhermex_core::traits::{Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};

const MCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const MCP_CALL_TIMEOUT: Duration = Duration::from_secs(120);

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

struct ConnectedMcpServer {
    _service: RunningService<RoleClient, ()>,
    peer: Peer<RoleClient>,
    tools: Vec<(McpToolInfo, Value)>,
}

struct ServerEntry {
    config_fingerprint: String,
    transport: McpTransport,
    enabled: bool,
    connection: Option<ConnectedMcpServer>,
    error: Option<String>,
    connecting: bool,
}

/// Manages persistent MCP client sessions (`stdio` and `Streamable HTTP`) per profile.
#[derive(Default, Clone)]
pub struct McpClientManager {
    profiles: Arc<RwLock<HashMap<String, BTreeMap<String, ServerEntry>>>>,
}

impl McpClientManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Ensures configured MCP servers for a profile are connected (reusing healthy sessions
    /// whose configuration has not changed) and returns all discovered tools as `Tool` adapters.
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
            if let Some(conn) = &entry.connection {
                for (info, schema) in &conn.tools {
                    adapters.push(Arc::new(McpToolAdapter {
                        server_name: server_name.clone(),
                        remote_name: info.name.clone(),
                        full_name: info.full_name.clone(),
                        description: info.description.clone(),
                        input_schema: schema.clone(),
                        peer: conn.peer.clone(),
                    }));
                }
            }
        }
        adapters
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
        let guard = self.profiles.read().await;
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
                        .map(|c| c.tools.iter().map(|(info, _)| info.clone()).collect())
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
                    McpServerStatus {
                        name: name.clone(),
                        transport: cfg.transport.clone(),
                        enabled: true,
                        connected: false,
                        tools: Vec::new(),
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
        let mut to_connect: Vec<(String, McpServerConfig, String)> = Vec::new();
        let mut stale_services: Vec<(String, RunningService<RoleClient, ()>)> = Vec::new();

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
                if let Some(mut entry) = map.remove(&key)
                    && let Some(conn) = entry.connection.take()
                {
                    stale_services.push((key, conn._service));
                }
            }

            for (name, cfg) in servers {
                let fp = config_fingerprint(cfg, profile_env);
                if !cfg.enabled {
                    if let Some(mut old) = map.remove(name)
                        && let Some(conn) = old.connection.take()
                    {
                        stale_services.push((name.clone(), conn._service));
                    }
                    map.insert(
                        name.clone(),
                        ServerEntry {
                            config_fingerprint: fp,
                            transport: cfg.transport.clone(),
                            enabled: false,
                            connection: None,
                            error: None,
                            connecting: false,
                        },
                    );
                    continue;
                }

                let needs_connect = match map.get(name) {
                    Some(entry) => {
                        entry.config_fingerprint != fp
                            || (!entry.connecting
                                && entry.connection.is_none()
                                && entry.error.is_none())
                    }
                    None => true,
                };

                if needs_connect {
                    if let Some(mut old) = map.remove(name)
                        && let Some(conn) = old.connection.take()
                    {
                        stale_services.push((name.clone(), conn._service));
                    }
                    // Placeholder under the lock so concurrent runs don't spawn the same server twice.
                    map.insert(
                        name.clone(),
                        ServerEntry {
                            config_fingerprint: fp.clone(),
                            transport: cfg.transport.clone(),
                            enabled: true,
                            connection: None,
                            error: None,
                            connecting: true,
                        },
                    );
                    to_connect.push((name.clone(), cfg.clone(), fp));
                }
            }
        }

        // Shut down stale connections outside the lock
        for (server_name, svc) in stale_services {
            let _ = tokio::time::timeout(Duration::from_secs(3), svc.cancel()).await;
            tracing::info!(
                event = "mcp.disconnected",
                profile = %profile_slug,
                server = %server_name,
                "mcp.disconnected"
            );
        }

        if to_connect.is_empty() {
            return;
        }

        // Connect each needed server outside the lock
        let mut results: Vec<(String, ServerEntry)> = Vec::with_capacity(to_connect.len());
        for (name, cfg, fp) in to_connect {
            let connect_started = Instant::now();
            let transport_label = match cfg.transport {
                McpTransport::Stdio => "stdio",
                McpTransport::StreamableHttp => "streamable_http",
            };
            match tokio::time::timeout(
                MCP_CONNECT_TIMEOUT,
                connect_mcp_server(&name, &cfg, profile_env),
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
                    results.push((
                        name,
                        ServerEntry {
                            config_fingerprint: fp,
                            transport: cfg.transport,
                            enabled: true,
                            connection: Some(conn),
                            error: None,
                            connecting: false,
                        },
                    ));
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
                    results.push((
                        name,
                        ServerEntry {
                            config_fingerprint: fp,
                            transport: cfg.transport,
                            enabled: true,
                            connection: None,
                            error: Some(err.to_string()),
                            connecting: false,
                        },
                    ));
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
                    results.push((
                        name,
                        ServerEntry {
                            config_fingerprint: fp,
                            transport: cfg.transport,
                            enabled: true,
                            connection: None,
                            error: Some(msg),
                            connecting: false,
                        },
                    ));
                }
            }
        }

        let mut guard = self.profiles.write().await;
        let map = guard.entry(profile_slug.to_string()).or_default();
        for (name, entry) in results {
            map.insert(name, entry);
        }
    }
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
            for (k, v) in profile_env {
                cmd.env(k, interpolate_env(v));
            }
            for (k, v) in &cfg.env {
                cmd.env(k, interpolate_env(v));
            }
            let transport = TokioChildProcess::new(cmd).map_err(|e| {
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

fn config_fingerprint(cfg: &McpServerConfig, profile_env: &BTreeMap<String, String>) -> String {
    serde_json::to_string(&(cfg, profile_env)).unwrap_or_default()
}

struct McpToolAdapter {
    server_name: String,
    remote_name: String,
    full_name: String,
    description: String,
    input_schema: Value,
    peer: Peer<RoleClient>,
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

        let mut params = CallToolRequestParams::new(self.remote_name.clone());
        if let Some(map) = args_map {
            params = params.with_arguments(map);
        }

        let call_fut = self.peer.call_tool(params);
        let outcome = tokio::select! {
            _ = ctx.cancel.cancelled() => {
                return Ok(ToolOutput {
                    content: format!("[MCP:{} tool '{}' cancelled]", self.server_name, self.remote_name),
                    is_error: true,
                });
            }
            res = tokio::time::timeout(MCP_CALL_TIMEOUT, call_fut) => res,
        };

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

        let content = if parts.is_empty() {
            "(empty MCP tool response)".to_string()
        } else {
            parts.join("\n")
        };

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
}

impl McpReloadTool {
    pub fn new(layout: ProfileLayout, manager: McpClientManager) -> Self {
        Self { layout, manager }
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
        let cfg = ProfileConfig::load_or_create(&self.layout.config_path())?;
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
}
