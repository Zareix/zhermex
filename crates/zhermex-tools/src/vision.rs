use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine;
use futures::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::RwLock;
use zhermex_core::config::{GlobalConfig, ProfileConfig};
use zhermex_core::traits::{
    ChatMessage, ChatRequest, ContentPart, LlmEvent, MessageRole, Tool, ToolContext,
    ToolDefinition, ToolOutput,
};
use zhermex_core::{Result, ZhermexError};

use crate::fs::resolve_path;

pub struct VisionAnalyzeTool {
    global_cfg: Arc<RwLock<GlobalConfig>>,
    profile_cfg: ProfileConfig,
}

impl VisionAnalyzeTool {
    pub fn new(global_cfg: Arc<RwLock<GlobalConfig>>, profile_cfg: ProfileConfig) -> Self {
        Self {
            global_cfg,
            profile_cfg,
        }
    }
}

#[derive(Deserialize)]
struct VisionAnalyzeArgs {
    image: String,
    prompt: Option<String>,
}

#[async_trait]
impl Tool for VisionAnalyzeTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "vision_analyze".to_string(),
            description: "Analyze an image (local file path or http/https/data URL) using the configured vision model.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "image": { "type": "string", "description": "Local image path or URL" },
                    "prompt": { "type": "string", "description": "Question or analysis instructions (default: describe the image in detail)" }
                },
                "required": ["image"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: VisionAnalyzeArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid vision_analyze args: {e}")))?;

        let image_url = if parsed.image.starts_with("http://")
            || parsed.image.starts_with("https://")
            || parsed.image.starts_with("data:")
        {
            parsed.image
        } else {
            let path = resolve_path(&ctx.workspace_dir, &parsed.image);
            let bytes = match tokio::fs::read(&path).await {
                Ok(b) => b,
                Err(e) => {
                    return Ok(ToolOutput {
                        content: format!("Error reading image {}: {e}", path.display()),
                        is_error: true,
                    });
                }
            };
            let mime = mime_guess::from_path(&path)
                .first_or_octet_stream()
                .essence_str()
                .to_string();
            let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
            format!("data:{mime};base64,{b64}")
        };

        let model_cfg = self
            .profile_cfg
            .vision_model
            .as_ref()
            .unwrap_or(&self.profile_cfg.model);

        let provider_cfg = {
            let global = self.global_cfg.read().await;
            global.providers.get(&model_cfg.provider).cloned()
        };
        let Some(provider_cfg) = provider_cfg else {
            return Ok(ToolOutput {
                content: format!(
                    "Vision provider '{}' is not configured in config.yaml.",
                    model_cfg.provider
                ),
                is_error: true,
            });
        };

        let provider = zhermex_providers::build_provider(&provider_cfg)?;
        let prompt = parsed
            .prompt
            .unwrap_or_else(|| "Describe this image clearly and accurately.".to_string());

        let req = ChatRequest {
            model: model_cfg.name.clone(),
            messages: vec![ChatMessage {
                role: MessageRole::User,
                parts: vec![
                    ContentPart::Text { text: prompt },
                    ContentPart::ImageUrl { url: image_url },
                ],
            }],
            tools: Vec::new(),
            temperature: model_cfg.temperature,
            max_tokens: model_cfg.max_tokens,
            session_id: ctx.session_id.clone(),
        };

        let mut stream = match provider.stream_chat(req).await {
            Ok(s) => s,
            Err(e) => {
                return Ok(ToolOutput {
                    content: format!("Vision model error: {e}"),
                    is_error: true,
                });
            }
        };

        let mut text = String::new();
        while let Some(item) = stream.next().await {
            match item {
                Ok(LlmEvent::TextDelta { delta }) => text.push_str(&delta),
                Err(e) => {
                    return Ok(ToolOutput {
                        content: format!("Vision stream error: {e}"),
                        is_error: true,
                    });
                }
                _ => {}
            }
        }

        Ok(ToolOutput {
            content: if text.is_empty() {
                "(vision model returned empty response)".to_string()
            } else {
                text
            },
            is_error: false,
        })
    }
}
