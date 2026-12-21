use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use eventsource_stream::Eventsource;
use futures::StreamExt;
use reqwest::StatusCode;
use reqwest::header::{
    AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, RETRY_AFTER,
};
use serde::Deserialize;
use serde_json::{Value, json};
use zhermex_core::config::{PromptCachingMode, ProviderConfig, interpolate_env};
use zhermex_core::traits::{
    ChatMessage, ChatRequest, ContentPart, LlmEvent, LlmEventStream, LlmProvider, MessageRole,
    ProviderModelInfo, TokenUsage,
};
use zhermex_core::{Result, ZhermexError};

/// /models cache entry: fetch time + payload, shared across clones.
type ModelsCache = Arc<Mutex<Option<(Instant, Vec<ProviderModelInfo>)>>>;

#[derive(Debug, Clone)]
pub struct OpenAiCompatProvider {
    client: reqwest::Client,
    endpoint: String,
    models_endpoint: String,
    api_key: String,
    default_headers: Vec<(String, String)>,
    prompt_cache_key_enabled: bool,
    cache_control_enabled: bool,
    /// /models cache: one fetch per 5 min across runs (compaction resolves
    /// its percent-based threshold from it on every tool iteration).
    models_cache: ModelsCache,
}

impl OpenAiCompatProvider {
    pub fn from_config(cfg: &ProviderConfig) -> Result<Self> {
        let base = cfg.base_url.trim_end_matches('/');
        if base.is_empty() {
            return Err(ZhermexError::Config(
                "provider base_url must not be empty".to_string(),
            ));
        }

        let (endpoint, models_endpoint) =
            if let Some(prefix) = base.strip_suffix("/chat/completions") {
                (base.to_string(), format!("{prefix}/models"))
            } else {
                (format!("{base}/chat/completions"), format!("{base}/models"))
            };

        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(120))
            .build()
            .map_err(|e| ZhermexError::Provider(format!("failed to build HTTP client: {e}")))?;

        let default_headers = cfg
            .default_headers
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();

        let prompt_cache_key_enabled =
            resolve_caching_mode(cfg.prompt_caching.prompt_cache_key, || {
                auto_prompt_cache_key_supported(base)
            });
        let cache_control_enabled = resolve_caching_mode(cfg.prompt_caching.cache_control, || {
            auto_cache_control_supported(base)
        });

        Ok(Self {
            client,
            endpoint,
            models_endpoint,
            api_key: cfg.resolved_api_key(),
            default_headers,
            prompt_cache_key_enabled,
            cache_control_enabled,
            models_cache: Arc::new(Mutex::new(None)),
        })
    }

    fn build_headers(
        &self,
        session_id: Option<&str>,
        ensure_opencode_session: bool,
    ) -> Result<HeaderMap> {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));

        let key = self.api_key.trim();
        if !key.is_empty() && !key.eq_ignore_ascii_case("none") {
            let val = HeaderValue::from_str(&format!("Bearer {key}")).map_err(|e| {
                ZhermexError::Config(format!("invalid provider API key header: {e}"))
            })?;
            headers.insert(AUTHORIZATION, val);
        }

        let effective_sid = session_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| {
                (ensure_opencode_session && self.endpoint.contains("opencode.ai"))
                    .then(|| uuid::Uuid::now_v7().to_string())
            });

        let mut has_opencode_session = false;
        for (k, raw_v) in &self.default_headers {
            let v = if let Some(sid) = effective_sid.as_deref() {
                interpolate_env(&raw_v.replace("${SESSION_ID}", sid))
            } else {
                interpolate_env(raw_v)
            };
            if v.is_empty() {
                continue;
            }
            if k.eq_ignore_ascii_case("x-opencode-session") {
                has_opencode_session = true;
            }
            let name = HeaderName::from_bytes(k.as_bytes()).map_err(|e| {
                ZhermexError::Config(format!("invalid provider header name '{k}': {e}"))
            })?;
            let val = HeaderValue::from_str(&v).map_err(|e| {
                ZhermexError::Config(format!("invalid provider header value for '{k}': {e}"))
            })?;
            headers.insert(name, val);
        }

        if !has_opencode_session
            && self.endpoint.contains("opencode.ai")
            && let Some(sid) = effective_sid.as_deref()
            && let Ok(val) = HeaderValue::from_str(sid)
        {
            headers.insert(HeaderName::from_static("x-opencode-session"), val);
        }

        Ok(headers)
    }

    /// Send the chat request with retry on transient failures (network error,
    /// 408/429/5xx). Only retries the pre-stream phase: once SSE bytes are
    /// flowing, a reconnect would duplicate already-emitted output.
    async fn send_chat_with_retry(
        &self,
        headers: &HeaderMap,
        payload: &Value,
        model: &str,
        session_id: &str,
    ) -> Result<reqwest::Response> {
        const MAX_ATTEMPTS: u32 = 3;
        const MAX_BACKOFF: Duration = Duration::from_secs(30);

        let host = endpoint_host(&self.endpoint);
        let mut attempt: u32 = 0;
        loop {
            attempt += 1;
            let result = self
                .client
                .post(&self.endpoint)
                .headers(headers.clone())
                .json(payload)
                .send()
                .await;

            match result {
                Ok(response) => {
                    let status = response.status();
                    if status.is_success() {
                        return Ok(response);
                    }
                    if !is_retryable_status(status) || attempt >= MAX_ATTEMPTS {
                        return Err(classify_provider_http_error(
                            status, response, &host, model, session_id, attempt,
                        )
                        .await);
                    }

                    let retry_after = response
                        .headers()
                        .get(RETRY_AFTER)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.trim().parse::<u64>().ok())
                        .map(|s| Duration::from_secs(s.min(MAX_BACKOFF.as_secs())));
                    let wait = retry_after.unwrap_or_else(|| {
                        Duration::from_secs(2u64.pow(attempt - 1).min(MAX_BACKOFF.as_secs()))
                    });
                    tracing::warn!(
                        event = "provider.retry",
                        provider = "openai_compat",
                        endpoint_host = %host,
                        model = %model,
                        session_id = %session_id,
                        attempt,
                        delay_ms = wait.as_millis() as u64,
                        status = status.as_u16(),
                        error_class = "provider_http",
                        "provider.retry"
                    );
                    tokio::time::sleep(wait).await;
                }
                Err(e) if attempt < MAX_ATTEMPTS => {
                    let wait = Duration::from_secs(2u64.pow(attempt - 1));
                    tracing::warn!(
                        event = "provider.retry",
                        provider = "openai_compat",
                        endpoint_host = %host,
                        model = %model,
                        session_id = %session_id,
                        attempt,
                        delay_ms = wait.as_millis() as u64,
                        status = 0u16,
                        error_class = "provider_transport",
                        error = %e.without_url(),
                        "provider.retry"
                    );
                    tokio::time::sleep(wait).await;
                }
                Err(e) => {
                    let err = e.without_url();
                    tracing::warn!(
                        event = "provider.error",
                        provider = "openai_compat",
                        endpoint_host = %host,
                        model = %model,
                        session_id = %session_id,
                        attempt,
                        status = 0u16,
                        error_class = "provider_transport",
                        error = %err,
                        "provider.error"
                    );
                    return Err(ZhermexError::Provider(format!(
                        "HTTP request failed: {err}"
                    )));
                }
            }
        }
    }
}

fn resolve_caching_mode(mode: PromptCachingMode, auto: impl FnOnce() -> bool) -> bool {
    match mode {
        PromptCachingMode::Auto => auto(),
        PromptCachingMode::Enabled => true,
        PromptCachingMode::Disabled => false,
    }
}

fn url_host(base_url: &str) -> String {
    let trimmed = base_url.trim();
    let rest = trimmed.split_once("://").map(|(_, r)| r).unwrap_or(trimmed);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    authority
        .rsplit('@')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// OpenAI-compatible endpoints known to accept the `prompt_cache_key` field.
fn auto_prompt_cache_key_supported(base_url: &str) -> bool {
    let host = url_host(base_url);
    host.ends_with("openai.com")
        || host.ends_with("openrouter.ai")
        || host.ends_with("opencode.ai")
        || host.ends_with("anthropic.com")
}

/// Anthropic/OpenRouter-compatible endpoints that accept explicit
/// `cache_control: {"type": "ephemeral"}` breakpoints.
fn auto_cache_control_supported(base_url: &str) -> bool {
    let host = url_host(base_url);
    host.ends_with("openrouter.ai") || host.ends_with("anthropic.com") || host.contains("anthropic")
}

/// Redacted endpoint label for logs: scheme + host[:port] only — strips
/// userinfo, path and query so credentials embedded in URLs are never logged.
fn endpoint_host(url: &str) -> String {
    let trimmed = url.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return String::new();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    if host.is_empty() {
        return String::new();
    }
    format!("{scheme}://{host}")
}

#[async_trait]
impl LlmProvider for OpenAiCompatProvider {
    async fn stream_chat(&self, req: ChatRequest) -> Result<LlmEventStream> {
        let payload = build_openai_payload_with_options(
            &req,
            PromptCachingOptions {
                prompt_cache_key: self.prompt_cache_key_enabled,
                cache_control: self.cache_control_enabled,
            },
        );
        let headers = self.build_headers(req.session_id.as_deref(), true)?;

        tracing::debug!(
            endpoint = %self.endpoint,
            model = %req.model,
            session_id = ?req.session_id,
            message_count = req.messages.len(),
            tool_count = req.tools.len(),
            "sending OpenAI-compatible chat request"
        );

        let session_id = req.session_id.as_deref().unwrap_or_default();
        let response = self
            .send_chat_with_retry(&headers, &payload, &req.model, session_id)
            .await?;

        let sse_stream = response.bytes_stream().eventsource();
        let mapped = sse_stream.flat_map(|event_res| {
            let items: Vec<Result<LlmEvent>> = match event_res {
                Err(e) => vec![Err(ZhermexError::Provider(format!(
                    "SSE stream read error: {e}"
                )))],
                Ok(ev) => {
                    let data = ev.data.trim();
                    if data.is_empty() {
                        Vec::new()
                    } else if data == "[DONE]" {
                        vec![Ok(LlmEvent::Done {
                            finish_reason: None,
                        })]
                    } else {
                        parse_sse_chunk(data)
                    }
                }
            };
            futures::stream::iter(items)
        });

        Ok(Box::pin(mapped))
    }

    async fn list_models(&self) -> Result<Vec<ProviderModelInfo>> {
        const MODELS_CACHE_TTL: Duration = Duration::from_secs(300);
        if let Some((at, cached)) = self
            .models_cache
            .lock()
            .expect("models cache poisoned")
            .as_ref()
            && at.elapsed() < MODELS_CACHE_TTL
        {
            return Ok(cached.clone());
        }

        let headers = self.build_headers(None, false)?;
        let response = self
            .client
            .get(&self.models_endpoint)
            .headers(headers)
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .map_err(|e| ZhermexError::Provider(format!("models HTTP request failed: {e}")))?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(ZhermexError::Provider(format!(
                "provider /models returned HTTP {}: {}",
                status.as_u16(),
                body.chars().take(300).collect::<String>()
            )));
        }

        let body = response
            .text()
            .await
            .map_err(|e| ZhermexError::Provider(format!("failed to read /models response: {e}")))?;
        let models = parse_models_payload(&body)?;
        *self.models_cache.lock().expect("models cache poisoned") =
            Some((Instant::now(), models.clone()));
        Ok(models)
    }
}

#[derive(Debug, Deserialize)]
struct ModelsListEnvelope {
    #[serde(default)]
    data: Vec<RawModelEntry>,
}

#[derive(Debug, Deserialize)]
struct RawModelEntry {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    owned_by: Option<String>,
    /// opencode-go: `limit.context`
    #[serde(default)]
    limit: Option<RawModelLimit>,
    /// OpenRouter / Ollama
    #[serde(default)]
    context_length: Option<u64>,
    /// vLLM
    #[serde(default)]
    max_model_len: Option<u64>,
    /// opencode-go / models.dev: `modalities: { input: [...] }`
    #[serde(default)]
    modalities: Option<RawModelModalities>,
    /// OpenRouter: `architecture: { input_modalities, modality }`
    #[serde(default)]
    architecture: Option<RawModelArchitecture>,
    /// Generic top-level `input_modalities: [...]`
    #[serde(default)]
    input_modalities: Option<Vec<String>>,
    /// Ollama / LM Studio / generic: `capabilities: { vision: bool }`
    #[serde(default)]
    capabilities: Option<RawModelCapabilities>,
    /// Flat `vision: bool`
    #[serde(default)]
    vision: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct RawModelLimit {
    #[serde(default)]
    context: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct RawModelModalities {
    #[serde(default)]
    input: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawModelArchitecture {
    #[serde(default)]
    input_modalities: Option<Vec<String>>,
    #[serde(default)]
    modality: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum BoolOrSupported {
    Bool(bool),
    Obj { supported: bool },
}

impl BoolOrSupported {
    fn as_bool(&self) -> bool {
        match *self {
            Self::Bool(v) => v,
            Self::Obj { supported } => supported,
        }
    }
}

#[derive(Debug, Deserialize)]
struct RawModelCapabilities {
    #[serde(default)]
    vision: Option<BoolOrSupported>,
}

fn modality_supports_image(modality: &str) -> bool {
    let m = modality.trim().to_ascii_lowercase();
    m == "image" || m.starts_with("image/") || m == "vision"
}

/// Derives `supports_vision` from the heterogeneous vision metadata formats
/// OpenAI-compatible servers expose (Ollama `capabilities`, opencode-go
/// `modalities.input` with MIME types like `image/png`, OpenRouter
/// `architecture`, or a flat `vision` flag).
fn extract_supports_vision(entry: &RawModelEntry) -> Option<bool> {
    if let Some(v) = entry
        .capabilities
        .as_ref()
        .and_then(|c| c.vision.as_ref())
        .map(BoolOrSupported::as_bool)
    {
        return Some(v);
    }
    if let Some(v) = entry.vision {
        return Some(v);
    }

    let modality_lists = [
        entry.modalities.as_ref().map(|m| m.input.as_slice()),
        entry
            .architecture
            .as_ref()
            .and_then(|a| a.input_modalities.as_deref()),
        entry.input_modalities.as_deref(),
    ];
    for list in modality_lists.into_iter().flatten() {
        if !list.is_empty() {
            return Some(list.iter().any(|m| modality_supports_image(m)));
        }
    }

    if let Some(modality) = entry
        .architecture
        .as_ref()
        .and_then(|a| a.modality.as_deref())
    {
        let lhs = modality.split("->").next().unwrap_or(modality);
        return Some(lhs.to_ascii_lowercase().contains("image"));
    }

    None
}

fn parse_models_payload(raw: &str) -> Result<Vec<ProviderModelInfo>> {
    let entries: Vec<RawModelEntry> =
        if let Ok(env) = serde_json::from_str::<ModelsListEnvelope>(raw) {
            env.data
        } else if let Ok(list) = serde_json::from_str::<Vec<RawModelEntry>>(raw) {
            list
        } else {
            return Err(ZhermexError::Provider(
                "unrecognized /models JSON payload".to_string(),
            ));
        };

    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for entry in entries {
        let supports_vision = extract_supports_vision(&entry);
        let id = entry.id.trim().to_string();
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let name = entry
            .name
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty() && n != &id);
        let owned_by = entry
            .owned_by
            .map(|o| o.trim().to_string())
            .filter(|o| !o.is_empty());
        let context_window = entry
            .limit
            .and_then(|l| l.context)
            .or(entry.context_length)
            .or(entry.max_model_len);
        models.push(ProviderModelInfo {
            id,
            name,
            owned_by,
            context_window,
            supports_vision,
        });
    }

    models.sort_by(|a, b| {
        let la = a.name.as_deref().unwrap_or(&a.id).to_lowercase();
        let lb = b.name.as_deref().unwrap_or(&b.id).to_lowercase();
        la.cmp(&lb).then_with(|| a.id.cmp(&b.id))
    });

    Ok(models)
}

#[derive(Debug, Clone, Copy, Default)]
struct PromptCachingOptions {
    prompt_cache_key: bool,
    cache_control: bool,
}

fn derive_prompt_cache_key(session_id: &str) -> Option<String> {
    let sid = session_id.trim();
    if sid.is_empty() {
        return None;
    }
    // OpenAI caps prompt_cache_key at 64 characters; UUIDv7 session ids fit
    // comfortably with the prefix.
    Some(format!("zhermex-{sid}").chars().take(64).collect())
}

fn attach_ephemeral_cache_control(msg: &mut Value) {
    let Some(content) = msg.get_mut("content") else {
        return;
    };
    match content {
        Value::String(text) if !text.is_empty() => {
            let text = std::mem::take(text);
            *content = json!([{
                "type": "text",
                "text": text,
                "cache_control": { "type": "ephemeral" },
            }]);
        }
        Value::Array(parts) => {
            let idx = parts
                .iter()
                .rposition(|p| p.get("type").and_then(Value::as_str) == Some("text"))
                .or_else(|| parts.len().checked_sub(1));
            if let Some(idx) = idx
                && let Some(block) = parts.get_mut(idx)
                && block.is_object()
            {
                block["cache_control"] = json!({ "type": "ephemeral" });
            }
        }
        _ => {}
    }
}

fn apply_cache_control_breakpoints(messages: &mut [Value]) {
    // Breakpoint 1: stable system prefix (first system block).
    if let Some(system) = messages
        .iter_mut()
        .find(|m| m.get("role").and_then(Value::as_str) == Some("system"))
    {
        attach_ephemeral_cache_control(system);
    }
    // Breakpoint 2: recent history boundary (last conversation message).
    if let Some(last) = messages
        .iter_mut()
        .rev()
        .find(|m| m.get("role").and_then(Value::as_str) != Some("system"))
    {
        attach_ephemeral_cache_control(last);
    }
}

#[cfg(test)]
fn build_openai_payload(req: &ChatRequest) -> Value {
    build_openai_payload_with_options(req, PromptCachingOptions::default())
}

fn build_openai_payload_with_options(req: &ChatRequest, options: PromptCachingOptions) -> Value {
    let mut messages: Vec<Value> = req.messages.iter().flat_map(serialize_message).collect();
    if options.cache_control {
        apply_cache_control_breakpoints(&mut messages);
    }

    let mut body = json!({
        "model": req.model,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
    });

    if let Some(temp) = req.temperature {
        body["temperature"] = json!(temp);
    }
    if let Some(max_tokens) = req.max_tokens {
        body["max_tokens"] = json!(max_tokens);
    }
    if options.prompt_cache_key
        && let Some(key) = req.session_id.as_deref().and_then(derive_prompt_cache_key)
    {
        body["prompt_cache_key"] = json!(key);
    }
    if !req.tools.is_empty() {
        let last_idx = req.tools.len() - 1;
        let tools: Vec<Value> = req
            .tools
            .iter()
            .enumerate()
            .map(|(idx, t)| {
                let mut tool = json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    }
                });
                // Breakpoint 3: cache the tool definitions block.
                if options.cache_control && idx == last_idx {
                    tool["cache_control"] = json!({ "type": "ephemeral" });
                }
                tool
            })
            .collect();
        body["tools"] = json!(tools);
    }

    body
}

fn serialize_message(msg: &ChatMessage) -> Vec<Value> {
    match msg.role {
        MessageRole::Tool => {
            let mut out = Vec::new();
            for part in &msg.parts {
                if let ContentPart::ToolResult {
                    tool_call_id,
                    content,
                    ..
                } = part
                {
                    out.push(json!({
                        "role": "tool",
                        "tool_call_id": tool_call_id,
                        "content": content,
                    }));
                }
            }
            out
        }
        MessageRole::Assistant => {
            let mut text_buf = String::new();
            let mut tool_calls = Vec::new();

            for part in &msg.parts {
                match part {
                    ContentPart::Text { text } => {
                        // Assistant text parts (e.g. hydrated `[Attached media: ...]`
                        // markers) must not be glued onto the previous part.
                        if !text_buf.is_empty() && !text.is_empty() && !text_buf.ends_with('\n') {
                            text_buf.push('\n');
                        }
                        text_buf.push_str(text);
                    }
                    ContentPart::ToolCall {
                        id,
                        name,
                        arguments,
                    } => {
                        let args_str = serde_json::to_string(arguments).unwrap_or_default();
                        tool_calls.push(json!({
                            "id": id,
                            "type": "function",
                            "function": {
                                "name": name,
                                "arguments": args_str,
                            }
                        }));
                    }
                    ContentPart::Thinking { .. }
                    | ContentPart::ImageUrl { .. }
                    | ContentPart::EmbedUrl { .. }
                    | ContentPart::Attachment { .. }
                    | ContentPart::ToolResult { .. } => {}
                }
            }

            let mut obj = json!({
                "role": "assistant",
                "content": if text_buf.is_empty() && !tool_calls.is_empty() { Value::Null } else { json!(text_buf) },
            });
            if !tool_calls.is_empty() {
                obj["tool_calls"] = json!(tool_calls);
            }
            vec![obj]
        }
        MessageRole::System | MessageRole::User => {
            let role = match msg.role {
                MessageRole::System => "system",
                MessageRole::User => "user",
                _ => unreachable!(),
            };
            let has_images = msg
                .parts
                .iter()
                .any(|p| matches!(p, ContentPart::ImageUrl { .. }));

            if !has_images {
                let text: String = msg
                    .parts
                    .iter()
                    .filter_map(|p| match p {
                        ContentPart::Text { text } => Some(text.clone()),
                        ContentPart::Attachment {
                            filename,
                            mime_type,
                            size_bytes,
                            ..
                        } => Some(format!(
                            "[attachment: {filename} ({mime_type}, {size_bytes} bytes)]"
                        )),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                vec![json!({ "role": role, "content": text })]
            } else {
                let parts: Vec<Value> = msg
                    .parts
                    .iter()
                    .filter_map(|p| match p {
                        ContentPart::Text { text } => Some(json!({
                            "type": "text",
                            "text": text,
                        })),
                        ContentPart::ImageUrl { url } => Some(json!({
                            "type": "image_url",
                            "image_url": { "url": url },
                        })),
                        ContentPart::Attachment {
                            filename,
                            mime_type,
                            size_bytes,
                            ..
                        } => Some(json!({
                            "type": "text",
                            "text": format!(
                                "[attachment: {filename} ({mime_type}, {size_bytes} bytes)]"
                            ),
                        })),
                        _ => None,
                    })
                    .collect();
                vec![json!({ "role": role, "content": parts })]
            }
        }
    }
}

#[derive(Debug, Deserialize)]
struct SseChunk {
    #[serde(default)]
    choices: Vec<SseChoice>,
    usage: Option<SseUsage>,
    error: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct SseChoice {
    delta: Option<SseDelta>,
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SseDelta {
    content: Option<String>,
    reasoning_content: Option<String>,
    reasoning: Option<String>,
    #[serde(default)]
    tool_calls: Vec<SseToolCallDelta>,
}

#[derive(Debug, Deserialize)]
struct SseToolCallDelta {
    index: usize,
    id: Option<String>,
    function: Option<SseFunctionDelta>,
}

#[derive(Debug, Deserialize)]
struct SseFunctionDelta {
    name: Option<String>,
    arguments: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SseUsage {
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
    total_tokens: Option<u64>,
    /// OpenAI: `prompt_tokens_details.cached_tokens`.
    prompt_tokens_details: Option<SsePromptTokensDetails>,
    /// Anthropic / OpenRouter.
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct SsePromptTokensDetails {
    cached_tokens: Option<u64>,
    /// OpenRouter uses `cache_write_tokens` for Anthropic cache creation.
    cache_write_tokens: Option<u64>,
}

/// Transient HTTP statuses worth retrying: timeout, rate limit and server errors.
fn is_retryable_status(status: StatusCode) -> bool {
    status == StatusCode::REQUEST_TIMEOUT
        || status == StatusCode::TOO_MANY_REQUESTS
        || status.is_server_error()
}

/// Extract a human-readable message from a provider error body:
/// OpenAI-style `{"error": {"message": ...}}` (nested or string), flat
/// `{"message": ...}`, or raw text as fallback.
fn extract_provider_error_message(body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body.trim()) {
        let msg = v
            .get("error")
            .and_then(|e| {
                e.get("message")
                    .and_then(|m| m.as_str().map(ToOwned::to_owned))
                    .or_else(|| e.as_str().map(ToOwned::to_owned))
            })
            .or_else(|| {
                v.get("message")
                    .and_then(|m| m.as_str().map(ToOwned::to_owned))
            });
        if let Some(msg) = msg {
            return msg;
        }
    }
    body.trim().to_string()
}

/// Distinguish a hard usage/quota exhaustion (retrying within seconds cannot
/// recover) from a transient per-minute rate limit.
fn is_usage_limit_exhausted(message: &str) -> bool {
    let m = message.to_lowercase();
    [
        "usage limit",
        "rate limit exceeded",
        "quota",
        "credit",
        "billing",
        "insufficient",
        "exceeded your",
    ]
    .iter()
    .any(|k| m.contains(k))
}

/// Build the final provider error from a non-retryable (or exhausted) HTTP response.
async fn classify_provider_http_error(
    status: StatusCode,
    response: reqwest::Response,
    host: &str,
    model: &str,
    session_id: &str,
    attempt: u32,
) -> ZhermexError {
    let body = response.text().await.unwrap_or_default();
    let message = extract_provider_error_message(&body);
    let message: String = message.chars().take(600).collect();

    let error_class =
        if status == StatusCode::TOO_MANY_REQUESTS && is_usage_limit_exhausted(&message) {
            "usage_limit"
        } else if status == StatusCode::TOO_MANY_REQUESTS {
            "rate_limit"
        } else {
            "provider_http"
        };
    let rendered = if error_class == "usage_limit" {
        format!("usage limit reached (HTTP 429): {message}")
    } else {
        format!("provider returned HTTP {}: {message}", status.as_u16())
    };

    tracing::warn!(
        event = "provider.error",
        provider = "openai_compat",
        endpoint_host = %host,
        model = %model,
        session_id = %session_id,
        attempt,
        status = status.as_u16(),
        error_class,
        error = %rendered,
        "provider.error"
    );

    ZhermexError::Provider(rendered)
}

pub(crate) fn parse_sse_chunk(data: &str) -> Vec<Result<LlmEvent>> {
    let chunk: SseChunk = match serde_json::from_str(data) {
        Ok(c) => c,
        Err(e) => {
            tracing::debug!(error = %e, payload_bytes = data.len(), "ignoring unparseable SSE chunk");
            return Vec::new();
        }
    };

    if let Some(err) = chunk.error {
        return vec![Err(ZhermexError::Provider(format!(
            "upstream stream error: {err}"
        )))];
    }

    let mut events = Vec::new();

    for choice in chunk.choices {
        if let Some(delta) = choice.delta {
            if let Some(reasoning) = delta.reasoning_content.or(delta.reasoning)
                && !reasoning.is_empty()
            {
                events.push(Ok(LlmEvent::ThinkingDelta { delta: reasoning }));
            }

            if let Some(content) = delta.content
                && !content.is_empty()
            {
                events.push(Ok(LlmEvent::TextDelta { delta: content }));
            }

            for tc in delta.tool_calls {
                let (name, arguments_delta) = match tc.function {
                    Some(f) => (f.name, f.arguments.unwrap_or_default()),
                    None => (None, String::new()),
                };
                events.push(Ok(LlmEvent::ToolCallDelta {
                    index: tc.index,
                    id: tc.id,
                    name,
                    arguments_delta,
                }));
            }
        }

        if let Some(reason) = choice.finish_reason
            && !reason.is_empty()
        {
            events.push(Ok(LlmEvent::Done {
                finish_reason: Some(reason),
            }));
        }
    }

    if let Some(usage) = chunk.usage {
        let prompt_tokens = usage.prompt_tokens.unwrap_or(0);
        let completion_tokens = usage.completion_tokens.unwrap_or(0);
        let total_tokens = usage
            .total_tokens
            .unwrap_or(prompt_tokens.saturating_add(completion_tokens));
        let details = usage.prompt_tokens_details.as_ref();
        let cached_tokens = details.and_then(|d| d.cached_tokens).unwrap_or(0);
        let cache_read_input_tokens = usage.cache_read_input_tokens.unwrap_or(0);
        let cache_creation_input_tokens = usage
            .cache_creation_input_tokens
            .or_else(|| details.and_then(|d| d.cache_write_tokens))
            .unwrap_or(0);
        events.push(Ok(LlmEvent::Usage(TokenUsage {
            prompt_tokens,
            completion_tokens,
            total_tokens,
            cached_tokens,
            cache_read_input_tokens,
            cache_creation_input_tokens,
        })));
    }

    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_multiple_assistant_text_parts_with_newline() {
        let msg = ChatMessage {
            role: MessageRole::Assistant,
            parts: vec![
                ContentPart::Text {
                    text: "done.".to_string(),
                },
                ContentPart::Text {
                    text: "[Attached media: \"a.png\" (image/png, 3 bytes)]".to_string(),
                },
            ],
        };
        let out = serialize_message(&msg);
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0]["content"],
            "done.\n[Attached media: \"a.png\" (image/png, 3 bytes)]"
        );

        // An existing trailing newline is never doubled.
        let msg = ChatMessage {
            role: MessageRole::Assistant,
            parts: vec![
                ContentPart::Text {
                    text: "line\n".to_string(),
                },
                ContentPart::Text {
                    text: "next".to_string(),
                },
            ],
        };
        let out = serialize_message(&msg);
        assert_eq!(out[0]["content"], "line\nnext");
    }

    #[test]
    fn extracts_error_message_from_provider_flavors() {
        assert_eq!(
            extract_provider_error_message(
                r#"{"error":{"message":"Rate limit reached for model","type":"rate_limit_error"}}"#
            ),
            "Rate limit reached for model"
        );
        assert_eq!(
            extract_provider_error_message(r#"{"error":"upstream overloaded"}"#),
            "upstream overloaded"
        );
        assert_eq!(
            extract_provider_error_message(r#"{"message":"usage limit reached"}"#),
            "usage limit reached"
        );
        assert_eq!(
            extract_provider_error_message("plain gateway error"),
            "plain gateway error"
        );
    }

    #[test]
    fn distinguishes_quota_exhaustion_from_transient_rate_limit() {
        assert!(is_usage_limit_exhausted(
            "You have exceeded your usage limit for this model"
        ));
        assert!(is_usage_limit_exhausted("insufficient credits"));
        assert!(is_usage_limit_exhausted("monthly quota exhausted"));
        assert!(!is_usage_limit_exhausted(
            "rate limit reached, please retry shortly"
        ));
    }

    #[test]
    fn endpoint_host_strips_userinfo_path_and_query() {
        assert_eq!(
            endpoint_host("https://user:secret@api.example.com/v1/chat?key=abc"),
            "https://api.example.com"
        );
        assert_eq!(
            endpoint_host("http://localhost:8787/v1"),
            "http://localhost:8787"
        );
        assert_eq!(endpoint_host("https://opencode.ai"), "https://opencode.ai");
        assert_eq!(endpoint_host("not a url"), "");
        assert_eq!(endpoint_host(""), "");
    }

    #[test]
    fn retryable_statuses_cover_timeout_rate_limit_and_server_errors() {
        assert!(is_retryable_status(StatusCode::TOO_MANY_REQUESTS));
        assert!(is_retryable_status(StatusCode::REQUEST_TIMEOUT));
        assert!(is_retryable_status(StatusCode::BAD_GATEWAY));
        assert!(is_retryable_status(StatusCode::SERVICE_UNAVAILABLE));
        assert!(!is_retryable_status(StatusCode::UNAUTHORIZED));
        assert!(!is_retryable_status(StatusCode::BAD_REQUEST));
    }

    #[test]
    fn parses_reasoning_text_tool_calls_and_usage_chunks() {
        let reasoning_chunk = r#"{"choices":[{"delta":{"reasoning_content":"Let me think..."}}]}"#;
        let evs = parse_sse_chunk(reasoning_chunk);
        assert_eq!(evs.len(), 1);
        match evs[0].as_ref().unwrap() {
            LlmEvent::ThinkingDelta { delta } => assert_eq!(delta, "Let me think..."),
            other => panic!("unexpected event: {other:?}"),
        }

        let text_chunk = r#"{"choices":[{"delta":{"content":"Hello!"}}]}"#;
        let evs = parse_sse_chunk(text_chunk);
        match evs[0].as_ref().unwrap() {
            LlmEvent::TextDelta { delta } => assert_eq!(delta, "Hello!"),
            other => panic!("unexpected event: {other:?}"),
        }

        let tc_chunk = r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"read_file","arguments":"{\"path\":"}}]}}]}"#;
        let evs = parse_sse_chunk(tc_chunk);
        match evs[0].as_ref().unwrap() {
            LlmEvent::ToolCallDelta {
                index,
                id,
                name,
                arguments_delta,
            } => {
                assert_eq!(*index, 0);
                assert_eq!(id.as_deref(), Some("call_1"));
                assert_eq!(name.as_deref(), Some("read_file"));
                assert_eq!(arguments_delta, "{\"path\":");
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let usage_chunk = r#"{"choices":[],"usage":{"prompt_tokens":120,"completion_tokens":45,"total_tokens":165}}"#;
        let evs = parse_sse_chunk(usage_chunk);
        match evs[0].as_ref().unwrap() {
            LlmEvent::Usage(u) => assert_eq!(u.total_tokens, 165),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn parses_openai_models_list_and_sorts_deduplicated() {
        let payload = r#"{
            "object": "list",
            "data": [
                {"id": "z-model", "name": "Zeta Model", "owned_by": "org"},
                {"id": "a-model", "name": "Alpha Model", "owned_by": "org"},
                {"id": "a-model", "name": "Alpha Duplicate"},
                {"id": "raw-id", "name": "raw-id"}
            ]
        }"#;
        let models = parse_models_payload(payload).unwrap();
        assert_eq!(models.len(), 3);
        assert_eq!(models[0].id, "a-model");
        assert_eq!(models[0].name.as_deref(), Some("Alpha Model"));
        assert_eq!(models[1].id, "raw-id");
        assert_eq!(models[1].name, None);
        assert_eq!(models[2].id, "z-model");
    }

    #[test]
    fn parses_context_windows_from_provider_flavors() {
        let payload = r#"{
            "object": "list",
            "data": [
                {"id": "opencode", "limit": {"context": 1000000}},
                {"id": "openrouter", "context_length": 131072},
                {"id": "vllm", "max_model_len": 32768},
                {"id": "plain"}
            ]
        }"#;
        let models = parse_models_payload(payload).unwrap();
        let window = |id: &str| {
            models
                .iter()
                .find(|m| m.id == id)
                .and_then(|m| m.context_window)
        };
        assert_eq!(window("opencode"), Some(1_000_000));
        assert_eq!(window("openrouter"), Some(131_072));
        assert_eq!(window("vllm"), Some(32_768));
        assert_eq!(window("plain"), None);
    }

    #[test]
    fn parses_supports_vision_from_provider_flavors() {
        let payload = r#"{
            "object": "list",
            "data": [
                {"id": "opencode-vision", "modalities": {"input": ["text", "image"]}},
                {"id": "opencode-text", "modalities": {"input": ["text"]}},
                {"id": "openrouter-arch", "architecture": {"input_modalities": ["text", "image"], "modality": "text+image->text"}},
                {"id": "openrouter-arch-str", "architecture": {"modality": "text->text"}},
                {"id": "generic-top", "input_modalities": ["image", "text"]},
                {"id": "ollama-vision", "capabilities": {"vision": true}},
                {"id": "ollama-text", "capabilities": {"vision": false}},
                {"id": "flat-vision", "vision": true},
                {"id": "plain-openai"}
            ]
        }"#;
        let models = parse_models_payload(payload).unwrap();
        let vision = |id: &str| {
            models
                .iter()
                .find(|m| m.id == id)
                .and_then(|m| m.supports_vision)
        };
        assert_eq!(vision("opencode-vision"), Some(true));
        assert_eq!(vision("opencode-text"), Some(false));
        assert_eq!(vision("openrouter-arch"), Some(true));
        assert_eq!(vision("openrouter-arch-str"), Some(false));
        assert_eq!(vision("generic-top"), Some(true));
        assert_eq!(vision("ollama-vision"), Some(true));
        assert_eq!(vision("ollama-text"), Some(false));
        assert_eq!(vision("flat-vision"), Some(true));
        assert_eq!(vision("plain-openai"), None);

        // OpenCode Go real format: MIME types in `modalities.input` and nested `capabilities` objects.
        let opencode_go_raw = r#"{
            "data": [
                {
                    "id": "deepseek-v4.1-flash",
                    "name": "DeepSeek V4.1 Flash 1017",
                    "modalities": { "input": ["text", "image/jpeg", "image/png", "image/gif", "image/webp"], "output": ["text"] },
                    "capabilities": { "tools": { "supported": true }, "reasoning": { "supported": true } }
                },
                {
                    "id": "deepseek-v4-pro",
                    "modalities": { "input": ["text"], "output": ["text"] }
                },
                {
                    "id": "nested-cap-vision",
                    "capabilities": { "vision": { "supported": true } }
                }
            ]
        }"#;
        let go_models = parse_models_payload(opencode_go_raw).unwrap();
        let go_vision = |id: &str| {
            go_models
                .iter()
                .find(|m| m.id == id)
                .and_then(|m| m.supports_vision)
        };
        assert_eq!(go_vision("deepseek-v4.1-flash"), Some(true));
        assert_eq!(go_vision("deepseek-v4-pro"), Some(false));
        assert_eq!(go_vision("nested-cap-vision"), Some(true));
    }

    #[test]
    fn serializes_user_attachment_parts_as_text() {
        let msg = |parts: Vec<ContentPart>| ChatMessage {
            role: MessageRole::User,
            parts,
        };
        let attachment = |parts: Vec<ContentPart>| {
            let json = build_openai_payload(&ChatRequest {
                model: "m".into(),
                messages: vec![msg(parts)],
                tools: vec![],
                temperature: None,
                max_tokens: None,
                session_id: None,
            });
            json["messages"][0]["content"].clone()
        };

        // Text-only fallback renders the attachment marker inline.
        let content = attachment(vec![
            ContentPart::Text {
                text: "summarize".into(),
            },
            ContentPart::Attachment {
                id: "a1".into(),
                filename: "notes.md".into(),
                mime_type: "text/markdown".into(),
                size_bytes: 2048,
            },
        ]);
        assert_eq!(
            content,
            json!("summarize\n[attachment: notes.md (text/markdown, 2048 bytes)]")
        );

        // Image messages embed the marker as a text part next to the image.
        let content = attachment(vec![
            ContentPart::ImageUrl {
                url: "https://x/img.png".into(),
            },
            ContentPart::Attachment {
                id: "a2".into(),
                filename: "data.csv".into(),
                mime_type: "text/csv".into(),
                size_bytes: 10,
            },
        ]);
        assert_eq!(content[0]["type"], json!("image_url"));
        assert_eq!(content[1]["type"], json!("text"));
        assert_eq!(
            content[1]["text"],
            json!("[attachment: data.csv (text/csv, 10 bytes)]")
        );

        // Assistant messages drop attachments like image URLs.
        let out = build_openai_payload(&ChatRequest {
            model: "m".into(),
            messages: vec![ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![ContentPart::Attachment {
                    id: "a3".into(),
                    filename: "f.bin".into(),
                    mime_type: "application/octet-stream".into(),
                    size_bytes: 1,
                }],
            }],
            tools: vec![],
            temperature: None,
            max_tokens: None,
            session_id: None,
        });
        assert_eq!(out["messages"][0]["content"], json!(""));
    }

    #[test]
    fn opencode_headers_always_include_session_id_on_chat() {
        use std::collections::BTreeMap;
        use zhermex_core::config::ProviderKind;

        let opencode = OpenAiCompatProvider::from_config(&ProviderConfig {
            kind: ProviderKind::OpenAiCompat,
            base_url: "https://opencode.ai/zen/go/v1".to_string(),
            api_key: "test-key".to_string(),
            default_headers: BTreeMap::new(),
            prompt_caching: Default::default(),
        })
        .unwrap();

        let explicit = opencode.build_headers(Some("sess-123"), true).unwrap();
        assert_eq!(
            explicit
                .get("x-opencode-session")
                .and_then(|v| v.to_str().ok()),
            Some("sess-123")
        );

        let fallback = opencode.build_headers(None, true).unwrap();
        let generated = fallback
            .get("x-opencode-session")
            .and_then(|v| v.to_str().ok())
            .expect("expected generated x-opencode-session fallback");
        assert!(!generated.is_empty());

        let models_headers = opencode.build_headers(None, false).unwrap();
        assert!(models_headers.get("x-opencode-session").is_none());

        let other = OpenAiCompatProvider::from_config(&ProviderConfig {
            kind: ProviderKind::OpenAiCompat,
            base_url: "https://api.openai.com/v1".to_string(),
            api_key: "test-key".to_string(),
            default_headers: BTreeMap::new(),
            prompt_caching: Default::default(),
        })
        .unwrap();
        let other_headers = other.build_headers(None, true).unwrap();
        assert!(other_headers.get("x-opencode-session").is_none());
    }

    #[test]
    fn auto_detects_prompt_caching_support_per_endpoint() {
        use zhermex_core::config::{PromptCachingConfig, ProviderKind};

        let provider = |base_url: &str, prompt_caching: PromptCachingConfig| {
            OpenAiCompatProvider::from_config(&ProviderConfig {
                kind: ProviderKind::OpenAiCompat,
                base_url: base_url.to_string(),
                api_key: "test-key".to_string(),
                default_headers: Default::default(),
                prompt_caching,
            })
            .unwrap()
        };

        let openrouter = provider("https://openrouter.ai/api/v1", Default::default());
        assert!(openrouter.prompt_cache_key_enabled);
        assert!(openrouter.cache_control_enabled);

        let openai = provider("https://api.openai.com/v1", Default::default());
        assert!(openai.prompt_cache_key_enabled);
        assert!(!openai.cache_control_enabled);

        let local = provider("http://127.0.0.1:8080/v1", Default::default());
        assert!(!local.prompt_cache_key_enabled);
        assert!(!local.cache_control_enabled);

        let forced = provider(
            "http://127.0.0.1:8080/v1",
            PromptCachingConfig {
                prompt_cache_key: PromptCachingMode::Enabled,
                cache_control: PromptCachingMode::Enabled,
            },
        );
        assert!(forced.prompt_cache_key_enabled);
        assert!(forced.cache_control_enabled);

        let disabled = provider(
            "https://openrouter.ai/api/v1",
            PromptCachingConfig {
                prompt_cache_key: PromptCachingMode::Disabled,
                cache_control: PromptCachingMode::Disabled,
            },
        );
        assert!(!disabled.prompt_cache_key_enabled);
        assert!(!disabled.cache_control_enabled);
    }

    #[test]
    fn serializes_cache_control_breakpoints_and_prompt_cache_key() {
        let req = ChatRequest {
            model: "anthropic/claude-sonnet-4".into(),
            messages: vec![
                ChatMessage {
                    role: MessageRole::System,
                    parts: vec![ContentPart::Text {
                        text: "stable prefix".into(),
                    }],
                },
                ChatMessage {
                    role: MessageRole::System,
                    parts: vec![ContentPart::Text {
                        text: "mutable memory".into(),
                    }],
                },
                ChatMessage {
                    role: MessageRole::User,
                    parts: vec![ContentPart::Text {
                        text: "hello".into(),
                    }],
                },
            ],
            tools: vec![
                zhermex_core::traits::ToolDefinition {
                    name: "a".into(),
                    description: "first".into(),
                    parameters: json!({"type": "object"}),
                },
                zhermex_core::traits::ToolDefinition {
                    name: "b".into(),
                    description: "last".into(),
                    parameters: json!({"type": "object"}),
                },
            ],
            temperature: None,
            max_tokens: None,
            session_id: Some("sess-123".into()),
        };

        let plain = build_openai_payload(&req);
        assert!(plain.get("prompt_cache_key").is_none());
        assert_eq!(plain["messages"][0]["content"], json!("stable prefix"));
        assert!(plain["tools"][1].get("cache_control").is_none());

        let cached = build_openai_payload_with_options(
            &req,
            PromptCachingOptions {
                prompt_cache_key: true,
                cache_control: true,
            },
        );
        assert_eq!(cached["prompt_cache_key"], json!("zhermex-sess-123"));
        // Stable system block gets a breakpoint; the mutable system block does not.
        assert_eq!(
            cached["messages"][0]["content"][0]["cache_control"],
            json!({"type": "ephemeral"})
        );
        assert_eq!(cached["messages"][1]["content"], json!("mutable memory"));
        // Recent history boundary.
        assert_eq!(
            cached["messages"][2]["content"][0]["cache_control"],
            json!({"type": "ephemeral"})
        );
        // Tool definitions: only the last one carries the breakpoint.
        assert!(cached["tools"][0].get("cache_control").is_none());
        assert_eq!(
            cached["tools"][1]["cache_control"],
            json!({"type": "ephemeral"})
        );

        // Without a session id no cache key is emitted.
        let mut no_sid = req.clone();
        no_sid.session_id = None;
        let cached = build_openai_payload_with_options(
            &no_sid,
            PromptCachingOptions {
                prompt_cache_key: true,
                cache_control: false,
            },
        );
        assert!(cached.get("prompt_cache_key").is_none());
    }

    #[test]
    fn parses_cached_tokens_across_provider_formats() {
        let openai = r#"{"choices":[],"usage":{"prompt_tokens":1000,"completion_tokens":50,"total_tokens":1050,"prompt_tokens_details":{"cached_tokens":800}}}"#;
        let evs = parse_sse_chunk(openai);
        match evs[0].as_ref().unwrap() {
            LlmEvent::Usage(u) => {
                assert_eq!(u.prompt_tokens, 1000);
                assert_eq!(u.cached_tokens, 800);
                assert_eq!(u.cache_read_input_tokens, 0);
                assert_eq!(u.cache_creation_input_tokens, 0);
                assert_eq!(u.cache_read_tokens(), 800);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let anthropic = r#"{"choices":[],"usage":{"prompt_tokens":200,"completion_tokens":30,"total_tokens":230,"cache_read_input_tokens":600,"cache_creation_input_tokens":150}}"#;
        let evs = parse_sse_chunk(anthropic);
        match evs[0].as_ref().unwrap() {
            LlmEvent::Usage(u) => {
                assert_eq!(u.cache_read_input_tokens, 600);
                assert_eq!(u.cache_creation_input_tokens, 150);
                assert_eq!(u.cache_read_tokens(), 600);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let openrouter = r#"{"choices":[],"usage":{"prompt_tokens":500,"completion_tokens":20,"prompt_tokens_details":{"cached_tokens":300,"cache_write_tokens":120}}}"#;
        let evs = parse_sse_chunk(openrouter);
        match evs[0].as_ref().unwrap() {
            LlmEvent::Usage(u) => {
                assert_eq!(u.total_tokens, 520);
                assert_eq!(u.cached_tokens, 300);
                assert_eq!(u.cache_creation_input_tokens, 120);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
}
