use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use futures::Stream;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use utoipa::ToSchema;

use crate::error::Result;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MessageRole {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentPart {
    Text {
        text: String,
    },
    Thinking {
        text: String,
    },
    ImageUrl {
        url: String,
    },
    EmbedUrl {
        url: String,
    },
    ToolCall {
        id: String,
        name: String,
        arguments: serde_json::Value,
    },
    ToolResult {
        tool_call_id: String,
        content: String,
        is_error: bool,
    },
    Attachment {
        id: String,
        filename: String,
        mime_type: String,
        size_bytes: u64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ChatMessage {
    pub role: MessageRole,
    pub parts: Vec<ContentPart>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolDefinition>,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct TokenUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    /// OpenAI `prompt_tokens_details.cached_tokens`.
    #[serde(default)]
    pub cached_tokens: u64,
    /// Anthropic / OpenRouter `cache_read_input_tokens`.
    #[serde(default)]
    pub cache_read_input_tokens: u64,
    /// Anthropic / OpenRouter `cache_creation_input_tokens`.
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
}

impl TokenUsage {
    /// Normalized cache-read count across provider flavors. `cached_tokens` and
    /// `cache_read_input_tokens` describe the same concept, so take the max to
    /// avoid double-counting gateways that emit both.
    pub fn cache_read_tokens(&self) -> u64 {
        self.cached_tokens.max(self.cache_read_input_tokens)
    }

    pub fn accumulate(&mut self, other: &TokenUsage) {
        self.prompt_tokens += other.prompt_tokens;
        self.completion_tokens += other.completion_tokens;
        self.total_tokens += other.total_tokens;
        self.cached_tokens += other.cached_tokens;
        self.cache_read_input_tokens += other.cache_read_input_tokens;
        self.cache_creation_input_tokens += other.cache_creation_input_tokens;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LlmEvent {
    ThinkingDelta {
        delta: String,
    },
    TextDelta {
        delta: String,
    },
    ToolCallDelta {
        index: usize,
        id: Option<String>,
        name: Option<String>,
        arguments_delta: String,
    },
    Usage(TokenUsage),
    Done {
        finish_reason: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct ProviderModelInfo {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub owned_by: Option<String>,
    /// Context window in tokens, when the provider exposes it
    /// (`limit.context` on opencode-go, `context_length` on OpenRouter,
    /// `max_model_len` on vLLM).
    #[serde(default)]
    pub context_window: Option<u64>,
    /// Whether the provider reports the model as vision-capable
    /// (`capabilities.vision` on Ollama, `input_modalities` on OpenRouter,
    /// `modalities.input` on opencode-go).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports_vision: Option<bool>,
}

pub type LlmEventStream = Pin<Box<dyn Stream<Item = Result<LlmEvent>> + Send>>;

#[async_trait]
pub trait LlmProvider: Send + Sync {
    async fn stream_chat(&self, req: ChatRequest) -> Result<LlmEventStream>;

    async fn list_models(&self) -> Result<Vec<ProviderModelInfo>> {
        Ok(Vec::new())
    }
}

pub type ToolOutputCallback = Arc<dyn Fn(String) + Send + Sync>;

#[derive(Clone)]
pub struct ToolContext {
    pub profile_slug: String,
    pub workspace_dir: PathBuf,
    pub session_id: Option<String>,
    pub run_id: Option<String>,
    pub request_id: Option<String>,
    pub user_id: Option<String>,
    pub cancel: CancellationToken,
    pub on_output: Option<ToolOutputCallback>,
}

impl ToolContext {
    pub fn emit_output(&self, chunk: impl Into<String>) {
        if let Some(cb) = &self.on_output {
            let text = chunk.into();
            if !text.is_empty() {
                cb(text);
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolOutput {
    pub content: String,
    pub is_error: bool,
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn definition(&self) -> ToolDefinition;
    async fn execute(&self, ctx: &ToolContext, args: serde_json::Value) -> Result<ToolOutput>;
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MemoryTarget {
    Memory,
    User,
    Soul,
}

#[async_trait]
pub trait MemoryStore: Send + Sync {
    async fn read(&self, target: MemoryTarget) -> Result<String>;
    async fn write(&self, target: MemoryTarget, content: &str) -> Result<()>;
    async fn patch(&self, target: MemoryTarget, old: &str, new: &str) -> Result<()>;
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct WebFetchRequest {
    pub url: String,
    #[serde(default)]
    pub max_chars: Option<usize>,
    #[serde(default)]
    pub raw: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WebFetchResult {
    pub content: String,
    pub is_error: bool,
}

#[async_trait]
pub trait WebFetchProvider: Send + Sync {
    fn name(&self) -> &'static str;
    async fn fetch(
        &self,
        req: WebFetchRequest,
        cancel: CancellationToken,
    ) -> Result<WebFetchResult>;
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Notification {
    pub title: String,
    pub body: String,
    pub url: Option<String>,
    pub group: Option<String>,
}

#[async_trait]
pub trait Notifier: Send + Sync {
    async fn send(&self, msg: Notification) -> Result<()>;
}
