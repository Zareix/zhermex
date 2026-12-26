use std::time::Duration;

use async_trait::async_trait;
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use uuid::Uuid;
use zhermex_core::code::{
    CodeWorker, WorkerConnectionStatus, WorkerLaunchRequest, WorkerLaunchResult, WorkerSkillInfo,
    WorkerThreadState,
};
use zhermex_core::{Result, ZhermexError};

const HTTP_TIMEOUT: Duration = Duration::from_secs(15);
const WS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const WS_RPC_TIMEOUT: Duration = Duration::from_secs(45);
const DEFAULT_PUBLIC_URL: &str = "https://app.t3.codes";
const PROTOCOL_HEADER: &str = "x-t3-orchestration-protocol";

#[derive(Debug, Clone)]
struct EnvironmentDescriptor {
    environment_id: String,
    label: String,
    server_version: String,
}

#[derive(Debug, Clone)]
struct ProjectInfo {
    id: String,
    title: String,
    workspace_root: Option<String>,
    deleted_at: Option<Value>,
}

/// T3 Code worker backed by native HTTP + Effect RPC over WebSocket.
pub struct T3CodeWorker {
    url: String,
    public_url: String,
    thread_url_template: Option<String>,
    token: String,
    client: reqwest::Client,
}

impl T3CodeWorker {
    pub fn new(
        url: String,
        public_url: String,
        thread_url_template: Option<String>,
        token: String,
    ) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(HTTP_TIMEOUT)
            .timeout(HTTP_TIMEOUT)
            .build()
            .expect("failed to build T3 HTTP client");
        Self {
            url: url.trim().trim_end_matches('/').to_string(),
            public_url: public_url.trim().trim_end_matches('/').to_string(),
            thread_url_template: thread_url_template
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            token: token.trim().to_string(),
            client,
        }
    }

    fn apply_headers(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        req.bearer_auth(&self.token).header(PROTOCOL_HEADER, "2")
    }

    async fn get_json(&self, path: &str) -> Result<Value> {
        let url = format!("{}{path}", self.url);
        let resp = self
            .apply_headers(self.client.get(&url))
            .send()
            .await
            .map_err(|e| {
                ZhermexError::Tool(format!("T3 HTTP request failed: {}", e.without_url()))
            })?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(ZhermexError::Tool(format!(
                "T3 API returned HTTP {} for {path}: {}",
                status.as_u16(),
                excerpt(&body)
            )));
        }
        serde_json::from_str(&body)
            .map_err(|e| ZhermexError::Tool(format!("invalid T3 JSON response for {path}: {e}")))
    }

    async fn post_json(&self, path: &str, payload: &Value) -> Result<Value> {
        let url = format!("{}{path}", self.url);
        let resp = self
            .apply_headers(self.client.post(&url))
            .json(payload)
            .send()
            .await
            .map_err(|e| {
                ZhermexError::Tool(format!("T3 HTTP request failed: {}", e.without_url()))
            })?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(ZhermexError::Tool(format!(
                "T3 API returned HTTP {} for {path}: {}",
                status.as_u16(),
                excerpt(&body)
            )));
        }
        serde_json::from_str(&body)
            .map_err(|e| ZhermexError::Tool(format!("invalid T3 JSON response for {path}: {e}")))
    }

    async fn fetch_environment(&self) -> Result<EnvironmentDescriptor> {
        let body = self.get_json("/.well-known/t3/environment").await?;
        let environment_id = body
            .get("environmentId")
            .or_else(|| body.get("environment_id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .ok_or_else(|| {
                ZhermexError::Tool("T3 environment descriptor is missing environmentId".into())
            })?;
        Ok(EnvironmentDescriptor {
            environment_id,
            label: body
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            server_version: body
                .get("serverVersion")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        })
    }

    async fn fetch_projects(&self) -> Result<Vec<ProjectInfo>> {
        let body = self.get_json("/api/projects").await?;
        let items = body
            .get("projects")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let projects = items
            .iter()
            .filter_map(|item| {
                let id = value_to_id(item.get("id")?)?;
                let title = item
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let workspace_root = item
                    .get("workspaceRoot")
                    .or_else(|| item.get("workspace_root"))
                    .or_else(|| item.get("cwd"))
                    .or_else(|| item.get("path"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                let deleted_at = item.get("deletedAt").filter(|v| !v.is_null()).cloned();
                Some(ProjectInfo {
                    id,
                    title,
                    workspace_root,
                    deleted_at,
                })
            })
            .collect();
        Ok(projects)
    }

    async fn resolve_project(&self, project_name: &str) -> Result<ProjectInfo> {
        let projects = self.fetch_projects().await?;
        let active: Vec<&ProjectInfo> =
            projects.iter().filter(|p| p.deleted_at.is_none()).collect();
        let wanted = project_name.trim();
        if let Some(found) = active.iter().find(|p| p.title.trim() == wanted) {
            return Ok((*found).clone());
        }
        if let Some(found) = active
            .iter()
            .find(|p| p.title.trim().eq_ignore_ascii_case(wanted))
        {
            return Ok((*found).clone());
        }
        let available: Vec<&str> = active.iter().map(|p| p.title.as_str()).collect();
        let available_str = if available.is_empty() {
            "none".to_string()
        } else {
            available.join(", ")
        };
        Err(ZhermexError::NotFound(format!(
            "T3 project '{project_name}' not found. Available projects: {available_str}"
        )))
    }

    async fn resolve_project_id(&self, project_name: &str) -> Result<String> {
        Ok(self.resolve_project(project_name).await?.id)
    }

    async fn mint_ws_ticket(&self) -> Result<String> {
        let body = self
            .post_json("/api/auth/websocket-ticket", &json!({}))
            .await?;
        body.get("ticket")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .ok_or_else(|| {
                ZhermexError::Tool("T3 websocket-ticket response missing 'ticket'".into())
            })
    }

    fn ws_url(&self, ticket: &str) -> Result<String> {
        let base = self.url.trim().trim_end_matches('/');
        let lower = base.to_ascii_lowercase();
        let ws_base = if lower.starts_with("https://") {
            format!("wss://{}", &base["https://".len()..])
        } else if lower.starts_with("http://") {
            format!("ws://{}", &base["http://".len()..])
        } else if lower.starts_with("wss://") {
            format!("wss://{}", &base["wss://".len()..])
        } else if lower.starts_with("ws://") {
            format!("ws://{}", &base["ws://".len()..])
        } else {
            return Err(ZhermexError::Config(format!(
                "T3 URL must start with http:// or https:// (got '{base}')"
            )));
        };
        Ok(format!(
            "{ws_base}/ws?orchestrationProtocol=2&wsTicket={}",
            percent_encode_component(ticket)
        ))
    }

    pub fn build_session_url(&self, environment_id: &str, thread_id: &str) -> Option<String> {
        render_session_url(
            &self.public_url,
            self.thread_url_template.as_deref(),
            environment_id,
            thread_id,
        )
    }

    async fn connect_and_rpc(&self, ticket: &str, method: &str, payload: Value) -> Result<Value> {
        let ws_url = self.ws_url(ticket)?;
        let mut request = ws_url
            .into_client_request()
            .map_err(|e| ZhermexError::Tool(format!("invalid T3 WebSocket URL: {e}")))?;
        request
            .headers_mut()
            .insert(PROTOCOL_HEADER, HeaderValue::from_static("2"));

        let (mut ws, _) = tokio::time::timeout(
            WS_HANDSHAKE_TIMEOUT,
            tokio_tungstenite::connect_async(request),
        )
        .await
        .map_err(|_| {
            ZhermexError::Tool(format!(
                "T3 WebSocket handshake timed out after {}s",
                WS_HANDSHAKE_TIMEOUT.as_secs()
            ))
        })?
        .map_err(|e| ZhermexError::Tool(format!("T3 WebSocket connect failed: {e}")))?;

        let request_id = "1".to_string();
        let request_frame = json!({
            "_tag": "Request",
            "id": request_id,
            "tag": method,
            "payload": payload,
            "headers": []
        });
        ws.send(Message::Text(request_frame.to_string().into()))
            .await
            .map_err(|e| ZhermexError::Tool(format!("T3 WebSocket send failed: {e}")))?;

        tokio::time::timeout(WS_RPC_TIMEOUT, async {
            while let Some(frame) = ws.next().await {
                let msg =
                    frame.map_err(|e| ZhermexError::Tool(format!("T3 WebSocket error: {e}")))?;
                match msg {
                    Message::Text(text) => {
                        let parsed: Value = serde_json::from_str(text.as_str()).map_err(|e| {
                            ZhermexError::Tool(format!("invalid T3 WS frame JSON: {e}"))
                        })?;
                        let items: Vec<&Value> = match &parsed {
                            Value::Array(items) => items.iter().collect(),
                            other => vec![other],
                        };
                        for item in items {
                            let tag = item.get("_tag").and_then(Value::as_str);
                            if tag == Some("Ping") {
                                ws.send(Message::Text(
                                    json!({ "_tag": "Pong" }).to_string().into(),
                                ))
                                .await
                                .map_err(|e| {
                                    ZhermexError::Tool(format!("T3 WebSocket pong failed: {e}"))
                                })?;
                                continue;
                            }
                            if tag == Some("Exit")
                                && id_matches(
                                    item.get("requestId").or_else(|| item.get("id")),
                                    &request_id,
                                )
                            {
                                return parse_exit_response(item);
                            }
                        }
                    }
                    Message::Close(_) => {
                        return Err(ZhermexError::Tool(
                            "T3 WebSocket closed before RPC response".into(),
                        ));
                    }
                    _ => {}
                }
            }
            Err(ZhermexError::Tool(
                "T3 WebSocket closed before RPC response".into(),
            ))
        })
        .await
        .map_err(|_| {
            ZhermexError::Tool(format!(
                "T3 RPC '{method}' timed out after {}s",
                WS_RPC_TIMEOUT.as_secs()
            ))
        })?
    }
}

fn render_session_url(
    public_url: &str,
    template: Option<&str>,
    environment_id: &str,
    thread_id: &str,
) -> Option<String> {
    let public = public_url.trim();
    let public = if public.is_empty() {
        DEFAULT_PUBLIC_URL
    } else {
        public
    };
    let public = public.trim_end_matches('/');
    let environment_id = percent_encode_component(environment_id);
    let thread_id = percent_encode_component(thread_id);
    if let Some(tpl) = template.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(
            tpl.replace("{public_url}", public)
                .replace("{environment_id}", &environment_id)
                .replace("{thread_id}", &thread_id),
        );
    }
    Some(format!("{public}/threads/{environment_id}/{thread_id}"))
}

fn excerpt(body: &str) -> String {
    body.trim().chars().take(300).collect()
}

fn value_to_id(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn percent_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn id_matches(value: Option<&Value>, expected: &str) -> bool {
    match value {
        Some(Value::String(s)) => s == expected,
        Some(Value::Number(n)) => n.to_string() == expected,
        _ => false,
    }
}

fn parse_exit_response(frame: &Value) -> Result<Value> {
    if let Some(exit) = frame.get("exit") {
        return parse_exit_value(exit);
    }
    if let Some(result) = frame.get("result")
        && result.get("_tag").is_some()
    {
        return parse_exit_value(result);
    }
    if let Some(cause) = frame.get("cause") {
        return Err(ZhermexError::Tool(format_rpc_error(cause)));
    }
    if let Some(value) = frame.get("value") {
        return Ok(value.clone());
    }
    // Exit payload without a nested wrapper: treat the frame itself as the exit.
    let has_failure_marker = frame.get("_tag").and_then(Value::as_str) == Some("Failure");
    if has_failure_marker {
        return Err(ZhermexError::Tool(format_rpc_error(
            frame.get("cause").unwrap_or(frame),
        )));
    }
    Ok(frame.clone())
}

fn parse_exit_value(exit: &Value) -> Result<Value> {
    match exit.get("_tag").and_then(Value::as_str) {
        Some("Success") => Ok(exit
            .get("value")
            .or_else(|| exit.get("result"))
            .cloned()
            .unwrap_or(Value::Null)),
        Some("Failure") => Err(ZhermexError::Tool(format_rpc_error(
            exit.get("cause").unwrap_or(exit),
        ))),
        _ => Ok(exit.clone()),
    }
}

fn format_rpc_error(value: &Value) -> String {
    fn collect(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                if let Some(msg) = map.get("message").and_then(Value::as_str) {
                    let msg = msg.trim();
                    if !msg.is_empty() && !out.iter().any(|existing| existing == msg) {
                        out.push(msg.to_string());
                    }
                }
                for key in ["error", "cause", "defect", "errors", "reason"] {
                    if let Some(inner) = map.get(key) {
                        collect(inner, out);
                    }
                }
            }
            Value::Array(items) => {
                for item in items {
                    collect(item, out);
                }
            }
            Value::String(msg)
                if !msg.trim().is_empty() && !out.iter().any(|existing| existing == msg.trim()) =>
            {
                out.push(msg.trim().to_string());
            }
            _ => {}
        }
    }
    let mut messages = Vec::new();
    collect(value, &mut messages);
    if messages.is_empty() {
        let raw = value.to_string();
        raw.chars().take(300).collect()
    } else {
        messages.join(": ")
    }
}

#[async_trait]
impl CodeWorker for T3CodeWorker {
    fn kind(&self) -> &'static str {
        "t3_code"
    }

    async fn test_connection(&self) -> Result<WorkerConnectionStatus> {
        let probe: Result<(String, String, String, usize)> = async {
            let env = self.fetch_environment().await?;
            let projects = self.fetch_projects().await?;
            let ticket = self.mint_ws_ticket().await?;
            let _ = self
                .connect_and_rpc(&ticket, "server.probe", json!({}))
                .await?;
            Ok((
                env.environment_id,
                env.label,
                env.server_version,
                projects.len(),
            ))
        }
        .await;

        Ok(match probe {
            Ok((environment_id, label, server_version, project_count)) => WorkerConnectionStatus {
                ok: true,
                kind: "t3_code".to_string(),
                identity: if label.is_empty() { None } else { Some(label) },
                detail: Some(format!(
                    "{project_count} projects, env {environment_id}, v{server_version}"
                )),
                error: None,
            },
            Err(err) => WorkerConnectionStatus {
                ok: false,
                kind: "t3_code".to_string(),
                identity: None,
                detail: None,
                error: Some(err.to_string()),
            },
        })
    }

    async fn launch_issue(&self, req: &WorkerLaunchRequest) -> Result<WorkerLaunchResult> {
        let model = req.model.trim();
        let Some((provider, model_id)) = model.split_once(':') else {
            return Err(ZhermexError::Validation(format!(
                "model '{model}' must be formatted as <provider_instance>:<model_id>"
            )));
        };
        let provider = provider.trim();
        let model_id = model_id.trim();
        if provider.is_empty() || model_id.is_empty() {
            return Err(ZhermexError::Validation(format!(
                "model '{model}' must be formatted as <provider_instance>:<model_id>"
            )));
        }

        let env = self.fetch_environment().await?;
        let project_id = self.resolve_project_id(&req.project).await?;
        let ticket = self.mint_ws_ticket().await?;
        let payload = json!({
            "commandId": Uuid::new_v4().to_string(),
            "creationSource": "mcp",
            "projectId": project_id,
            "title": req.title,
            "modelSelection": {
                "instanceId": provider,
                "model": model_id
            },
            "runtimeMode": "full-access",
            "interactionMode": "default",
            "workspaceStrategy": {
                "type": "worktree",
                "baseRef": req.base_ref,
                "startFromOrigin": true
            },
            "initialMessage": {
                "text": req.prompt,
                "attachments": []
            }
        });
        let result = self
            .connect_and_rpc(&ticket, "orchestration.launchThread", payload)
            .await?;
        let thread_id = result
            .get("threadId")
            .and_then(value_to_id)
            .or_else(|| result.get("thread_id").and_then(value_to_id))
            .or_else(|| result.pointer("/thread/id").and_then(value_to_id))
            .or_else(|| result.pointer("/threadId/value").and_then(value_to_id))
            .ok_or_else(|| {
                ZhermexError::Tool(format!(
                    "T3 launchThread response missing threadId: {}",
                    excerpt(&result.to_string())
                ))
            })?;
        let session_url = self.build_session_url(&env.environment_id, &thread_id);
        Ok(WorkerLaunchResult {
            environment_id: env.environment_id,
            thread_id,
            session_url,
        })
    }

    fn build_session_url(&self, environment_id: &str, thread_id: &str) -> Option<String> {
        render_session_url(
            &self.public_url,
            self.thread_url_template.as_deref(),
            environment_id,
            thread_id,
        )
    }

    async fn list_skills(
        &self,
        project: Option<&str>,
        provider_instance: Option<&str>,
    ) -> Result<Vec<WorkerSkillInfo>> {
        let cwd = match project.map(str::trim).filter(|s| !s.is_empty()) {
            Some(project_name) => self.resolve_project(project_name).await?.workspace_root,
            None => None,
        };
        let instance = provider_instance.map(str::trim).filter(|s| !s.is_empty());

        let ticket = self.mint_ws_ticket().await?;
        let payload = if let Some(cwd_val) = cwd.as_deref() {
            let mut req = serde_json::Map::new();
            if let Some(inst) = instance {
                req.insert("instanceId".to_string(), Value::String(inst.to_string()));
            }
            req.insert("cwd".to_string(), Value::String(cwd_val.to_string()));
            match self
                .connect_and_rpc(&ticket, "server.refreshProviders", Value::Object(req))
                .await
            {
                Ok(val) => val,
                Err(_) => {
                    let fallback_ticket = self.mint_ws_ticket().await?;
                    self.connect_and_rpc(&fallback_ticket, "server.getConfig", json!({}))
                        .await?
                }
            }
        } else {
            self.connect_and_rpc(&ticket, "server.getConfig", json!({}))
                .await?
        };

        Ok(extract_skills_from_providers_payload(
            &payload,
            cwd.as_deref(),
            instance,
        ))
    }

    async fn thread_state(&self, thread_id: &str) -> WorkerThreadState {
        let trimmed = thread_id.trim();
        if trimmed.is_empty() {
            return WorkerThreadState::Unknown;
        }
        let path = format!(
            "/api/orchestration/threads/{}",
            percent_encode_component(trimmed)
        );
        match self.get_json(&path).await {
            Ok(body) => classify_thread_snapshot(&body),
            Err(err) => {
                tracing::debug!(thread_id = %trimmed, error = %err, "T3 thread state lookup failed");
                WorkerThreadState::Unknown
            }
        }
    }
}

fn classify_thread_snapshot(body: &Value) -> WorkerThreadState {
    let Some(runs) = body
        .get("projection")
        .and_then(|p| p.get("runs"))
        .and_then(Value::as_array)
    else {
        return WorkerThreadState::Unknown;
    };
    if runs.is_empty() {
        // A freshly created thread may not have projected its first run yet.
        return WorkerThreadState::Active;
    }
    let all_terminal = runs.iter().all(|run| {
        matches!(
            run.get("status").and_then(Value::as_str),
            Some("completed" | "interrupted" | "failed" | "cancelled" | "rolled_back")
        )
    });
    if !all_terminal {
        return WorkerThreadState::Active;
    }
    let pending_request = body
        .get("projection")
        .and_then(|p| p.get("runtimeRequests"))
        .and_then(Value::as_array)
        .is_some_and(|requests| {
            requests
                .iter()
                .any(|req| req.get("status").and_then(Value::as_str) == Some("pending"))
        });
    if pending_request {
        WorkerThreadState::Active
    } else {
        WorkerThreadState::Settled
    }
}

fn normalize_cwd(path: &str) -> &str {
    let trimmed = path.trim();
    if trimmed == "/" {
        trimmed
    } else {
        trimmed.trim_end_matches('/')
    }
}

fn provider_matches_instance(provider: &Value, wanted: &str) -> bool {
    for key in ["instanceId", "id", "provider", "kind"] {
        if let Some(val) = provider.get(key).and_then(Value::as_str)
            && val.trim().eq_ignore_ascii_case(wanted)
        {
            return true;
        }
    }
    false
}

fn parse_skills_array(value: Option<&Value>) -> Vec<WorkerSkillInfo> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        match item {
            Value::Object(obj) => {
                let raw_name = obj
                    .get("name")
                    .or_else(|| obj.get("slug"))
                    .or_else(|| obj.get("id"))
                    .and_then(Value::as_str)
                    .map(|s| s.trim().trim_start_matches('$'))
                    .unwrap_or_default();
                if raw_name.is_empty() {
                    continue;
                }
                let description = obj
                    .get("description")
                    .or_else(|| obj.get("summary"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or_default()
                    .to_string();
                out.push(WorkerSkillInfo {
                    name: raw_name.to_string(),
                    description,
                });
            }
            Value::String(raw) => {
                let name = raw.trim().trim_start_matches('$');
                if !name.is_empty() {
                    out.push(WorkerSkillInfo {
                        name: name.to_string(),
                        description: String::new(),
                    });
                }
            }
            _ => {}
        }
    }
    out
}

fn extract_skills_from_providers_payload(
    payload: &Value,
    cwd: Option<&str>,
    provider_instance: Option<&str>,
) -> Vec<WorkerSkillInfo> {
    let providers = payload
        .get("providers")
        .and_then(Value::as_array)
        .or_else(|| payload.as_array());
    let Some(providers) = providers else {
        return Vec::new();
    };

    let wanted_instance = provider_instance.map(str::trim).filter(|s| !s.is_empty());
    let wanted_cwd = cwd.map(normalize_cwd).filter(|s| !s.is_empty());

    let mut deduped: std::collections::BTreeMap<String, WorkerSkillInfo> =
        std::collections::BTreeMap::new();

    for provider in providers {
        if let Some(inst) = wanted_instance
            && !provider_matches_instance(provider, inst)
        {
            continue;
        }
        let mut skills = Vec::new();
        if let Some(target_cwd) = wanted_cwd
            && let Some(snapshots) = provider.get("workspaceSnapshots").and_then(Value::as_array)
            && let Some(snapshot) = snapshots.iter().find(|snap| {
                snap.get("cwd")
                    .or_else(|| snap.get("workspaceRoot"))
                    .or_else(|| snap.get("path"))
                    .and_then(Value::as_str)
                    .map(normalize_cwd)
                    .is_some_and(|c| c == target_cwd)
            })
        {
            skills = parse_skills_array(snapshot.get("skills"));
        }
        if skills.is_empty() {
            skills = parse_skills_array(provider.get("skills"));
        }
        for skill in skills {
            let key = skill.name.to_ascii_lowercase();
            deduped
                .entry(key)
                .and_modify(|existing| {
                    if existing.description.is_empty() && !skill.description.is_empty() {
                        existing.description = skill.description.clone();
                    }
                })
                .or_insert(skill);
        }
    }

    let mut out: Vec<WorkerSkillInfo> = deduped.into_values().collect();
    out.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_default_and_template_session_urls() {
        let worker = T3CodeWorker::new(
            "http://localhost:3773/".to_string(),
            "https://app.t3.codes/".to_string(),
            None,
            "tok".to_string(),
        );
        assert_eq!(
            worker.build_session_url("env1", "thr1").as_deref(),
            Some("https://app.t3.codes/threads/env1/thr1")
        );
        let templated = T3CodeWorker::new(
            "http://localhost:3773".to_string(),
            "https://ui.example".to_string(),
            Some("{public_url}/e/{environment_id}/t/{thread_id}".to_string()),
            "tok".to_string(),
        );
        assert_eq!(
            templated.build_session_url("env1", "thr1").as_deref(),
            Some("https://ui.example/e/env1/t/thr1")
        );
    }

    #[test]
    fn converts_http_base_to_websocket_url() {
        let worker = T3CodeWorker::new(
            "https://t3.example/".to_string(),
            String::new(),
            None,
            "tok".to_string(),
        );
        assert_eq!(
            worker.ws_url("a+b/c=").unwrap(),
            "wss://t3.example/ws?orchestrationProtocol=2&wsTicket=a%2Bb%2Fc%3D"
        );

        let upper = T3CodeWorker::new(
            "HTTPS://T3.Example/".to_string(),
            String::new(),
            None,
            "tok".to_string(),
        );
        assert_eq!(
            upper.ws_url("t").unwrap(),
            "wss://T3.Example/ws?orchestrationProtocol=2&wsTicket=t"
        );
        let upper_http = T3CodeWorker::new(
            "HTTP://localhost:3773".to_string(),
            String::new(),
            None,
            "tok".to_string(),
        );
        assert_eq!(
            upper_http.ws_url("t").unwrap(),
            "ws://localhost:3773/ws?orchestrationProtocol=2&wsTicket=t"
        );
    }

    #[test]
    fn percent_encodes_session_url_segments() {
        let worker = T3CodeWorker::new(
            "http://localhost:3773".to_string(),
            "https://app.t3.codes/".to_string(),
            None,
            "tok".to_string(),
        );
        assert_eq!(
            worker.build_session_url("env/1", "thr 2").as_deref(),
            Some("https://app.t3.codes/threads/env%2F1/thr%202")
        );
        let templated = T3CodeWorker::new(
            "http://localhost:3773".to_string(),
            "https://ui.example".to_string(),
            Some("{public_url}/e/{environment_id}/t/{thread_id}".to_string()),
            "tok".to_string(),
        );
        assert_eq!(
            templated.build_session_url("env?1", "thr#2").as_deref(),
            Some("https://ui.example/e/env%3F1/t/thr%232")
        );
    }

    #[test]
    fn parses_exit_success_and_failure() {
        let ok_frame = json!({
            "_tag": "Exit",
            "requestId": "1",
            "exit": { "_tag": "Success", "value": { "threadId": "thr-9" } }
        });
        let value = parse_exit_response(&ok_frame).unwrap();
        assert_eq!(value["threadId"], "thr-9");

        let err_frame = json!({
            "_tag": "Exit",
            "requestId": 1,
            "exit": {
                "_tag": "Failure",
                "cause": { "_tag": "Fail", "error": { "message": "boom" } }
            }
        });
        let err = parse_exit_response(&err_frame).unwrap_err();
        assert!(err.to_string().contains("boom"));
        assert!(id_matches(Some(&json!(1)), "1"));
    }

    #[test]
    fn extracts_skills_from_workspace_snapshot_and_provider_catalog() {
        let payload = json!({
            "providers": [
                {
                    "instanceId": "opencode",
                    "skills": [
                        { "name": "how-to", "description": "Global how-to" },
                        { "name": "commit-release", "description": "Release workflow" }
                    ],
                    "workspaceSnapshots": [
                        {
                            "cwd": "/data/dev/zhermex/",
                            "skills": [
                                { "name": "update-deps", "description": "Update deps" },
                                { "name": "commit-release", "description": "Workspace release" },
                                { "name": "browser", "description": "Browser helper" }
                            ]
                        }
                    ]
                },
                {
                    "instanceId": "antigravity",
                    "skills": [
                        { "name": "swarm", "description": "Multi-agent swarm" },
                        { "name": "commit-release", "description": "AGY release" }
                    ]
                }
            ]
        });

        let ws_skills = extract_skills_from_providers_payload(
            &payload,
            Some("/data/dev/zhermex"),
            Some("opencode"),
        );
        let ws_names: Vec<&str> = ws_skills.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(ws_names, vec!["browser", "commit-release", "update-deps"]);
        assert_eq!(ws_skills[1].description, "Workspace release");

        // Falls back to machine catalog when workspaceSnapshot doesn't match cwd
        let agy_skills = extract_skills_from_providers_payload(
            &payload,
            Some("/data/dev/zhermex"),
            Some("antigravity"),
        );
        let agy_names: Vec<&str> = agy_skills.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(agy_names, vec!["commit-release", "swarm"]);
    }

    #[test]
    fn classifies_thread_snapshot_settled_active_and_unknown() {
        let settled = json!({
            "projection": {
                "runs": [
                    { "status": "completed" },
                    { "status": "failed" },
                    { "status": "cancelled" },
                    { "status": "interrupted" },
                    { "status": "rolled_back" }
                ],
                "runtimeRequests": [
                    { "status": "resolved" },
                    { "status": "expired" },
                    { "status": "cancelled" }
                ]
            }
        });
        assert_eq!(
            classify_thread_snapshot(&settled),
            WorkerThreadState::Settled
        );

        for active_status in ["preparing", "queued", "starting", "running", "waiting"] {
            let payload = json!({
                "projection": {
                    "runs": [{ "status": "completed" }, { "status": active_status }],
                    "runtimeRequests": []
                }
            });
            assert_eq!(
                classify_thread_snapshot(&payload),
                WorkerThreadState::Active,
                "status {active_status} should stay active"
            );
        }

        let pending_approval = json!({
            "projection": {
                "runs": [{ "status": "completed" }],
                "runtimeRequests": [{ "status": "pending" }]
            }
        });
        assert_eq!(
            classify_thread_snapshot(&pending_approval),
            WorkerThreadState::Active
        );
        assert_eq!(
            classify_thread_snapshot(&json!({ "projection": { "runs": [] } })),
            WorkerThreadState::Active
        );
        assert_eq!(
            classify_thread_snapshot(&json!({})),
            WorkerThreadState::Unknown
        );
        assert_eq!(
            classify_thread_snapshot(&json!({ "projection": { "runs": "nope" } })),
            WorkerThreadState::Unknown
        );
    }

    #[tokio::test]
    async fn thread_state_is_unknown_on_missing_thread_or_http_error() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let n = socket.read(&mut buf).await.unwrap();
            let request = String::from_utf8_lossy(&buf[..n]).to_string();
            socket
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
            request
        });

        let worker = T3CodeWorker::new(
            format!("http://{addr}"),
            String::new(),
            None,
            "tok".to_string(),
        );
        assert_eq!(
            worker.thread_state("thr/missing 1").await,
            WorkerThreadState::Unknown
        );
        let request = server.await.unwrap();
        assert!(
            request.starts_with("GET /api/orchestration/threads/thr%2Fmissing%201 "),
            "unexpected request: {request}"
        );
    }
}
