use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use zhermex_core::profile::ProfileLayout;
use zhermex_core::traits::{
    MemoryStore, MemoryTarget, Tool, ToolContext, ToolDefinition, ToolOutput,
};
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::ProfileStore;

use crate::versioning::{
    RevisionOrigin, capture_memory_baseline, record_memory_baseline, record_memory_revision,
};

const RECOMMENDED_MEMORY_CHARS: usize = 12_000;
const RECOMMENDED_USER_CHARS: usize = 6_000;
const RECOMMENDED_SOUL_CHARS: usize = 16_000;

#[derive(Clone)]
pub struct MarkdownMemoryStore {
    layout: ProfileLayout,
}

impl MarkdownMemoryStore {
    pub fn new(layout: ProfileLayout) -> Self {
        Self { layout }
    }

    pub fn layout(&self) -> &ProfileLayout {
        &self.layout
    }

    pub fn path_for(&self, target: MemoryTarget) -> PathBuf {
        match target {
            MemoryTarget::Memory => self.layout.memory_path(),
            MemoryTarget::User => self.layout.user_path(),
            MemoryTarget::Soul => self.layout.soul_path(),
        }
    }

    /// Soft advisory guideline for prompt size (never blocks reads or writes).
    pub fn recommended_chars_for(&self, target: MemoryTarget) -> usize {
        match target {
            MemoryTarget::Memory => RECOMMENDED_MEMORY_CHARS,
            MemoryTarget::User => RECOMMENDED_USER_CHARS,
            MemoryTarget::Soul => RECOMMENDED_SOUL_CHARS,
        }
    }

    fn write_atomic(&self, target: MemoryTarget, content: &str) -> Result<()> {
        let path = self.path_for(target);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("md.tmp");
        std::fs::write(&tmp, content)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }
}

#[async_trait]
impl MemoryStore for MarkdownMemoryStore {
    async fn read(&self, target: MemoryTarget) -> Result<String> {
        let path = self.path_for(target);
        if !path.exists() {
            return Ok(String::new());
        }
        Ok(std::fs::read_to_string(path)?)
    }

    async fn write(&self, target: MemoryTarget, content: &str) -> Result<()> {
        self.write_atomic(target, content)
    }

    async fn patch(&self, target: MemoryTarget, old: &str, new: &str) -> Result<()> {
        let current = self.read(target).await?;
        let matches = current.matches(old).count();
        if matches == 0 {
            return Err(ZhermexError::Validation(format!(
                "old_text not found in {target:?}"
            )));
        }
        if matches > 1 {
            return Err(ZhermexError::Validation(format!(
                "old_text matched {matches} times in {target:?}; provide more context"
            )));
        }
        let updated = current.replacen(old, new, 1);
        self.write_atomic(target, &updated)
    }
}

pub struct MemoryReadTool {
    store: Arc<MarkdownMemoryStore>,
}

impl MemoryReadTool {
    pub fn new(store: Arc<MarkdownMemoryStore>) -> Self {
        Self { store }
    }
}

#[derive(Deserialize)]
struct MemoryReadArgs {
    target: MemoryTarget,
}

#[async_trait]
impl Tool for MemoryReadTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "memory_read".to_string(),
            description: "Read MEMORY.md ('memory'), USER.md ('user'), or SOUL.md ('soul') along with character budget usage.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "target": { "type": "string", "enum": ["memory", "user", "soul"] }
                },
                "required": ["target"]
            }),
        }
    }

    async fn execute(&self, _ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: MemoryReadArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid memory_read args: {e}")))?;
        let content = self.store.read(parsed.target).await?;
        let len = content.chars().count();
        let recommended = self.store.recommended_chars_for(parsed.target);
        let note = if len > recommended {
            format!(" — exceeds recommended {recommended} chars")
        } else {
            String::new()
        };
        Ok(ToolOutput {
            content: format!("[{:?}: {len} chars{note}]\n\n{content}", parsed.target),
            is_error: false,
        })
    }
}

pub struct MemoryWriteTool {
    store: Arc<MarkdownMemoryStore>,
    profile_store: ProfileStore,
}

impl MemoryWriteTool {
    pub fn new(store: Arc<MarkdownMemoryStore>, profile_store: ProfileStore) -> Self {
        Self {
            store,
            profile_store,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum MemoryWriteMode {
    Replace,
    Append,
    Patch,
}

#[derive(Deserialize)]
struct MemoryWriteArgs {
    target: MemoryTarget,
    mode: MemoryWriteMode,
    content: String,
    old_text: Option<String>,
}

#[async_trait]
impl Tool for MemoryWriteTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "memory_write".to_string(),
            description: "Update MEMORY.md ('memory'), USER.md ('user'), or SOUL.md ('soul') using replace, append, or patch mode. Only call this tool when the user explicitly asks you to remember, save, or edit memory/profile notes — do not write proactively.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "target": { "type": "string", "enum": ["memory", "user", "soul"] },
                    "mode": { "type": "string", "enum": ["replace", "append", "patch"] },
                    "content": { "type": "string", "description": "New content (or replacement text for patch mode)" },
                    "old_text": { "type": "string", "description": "Required when mode='patch'" }
                },
                "required": ["target", "mode", "content"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: MemoryWriteArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid memory_write args: {e}")))?;

        let baseline =
            capture_memory_baseline(&self.profile_store, self.store.layout(), parsed.target)?;

        let result = match parsed.mode {
            MemoryWriteMode::Replace => self.store.write(parsed.target, &parsed.content).await,
            MemoryWriteMode::Append => {
                let mut current = self.store.read(parsed.target).await?;
                if !current.is_empty() && !current.ends_with('\n') {
                    current.push('\n');
                }
                current.push_str(&parsed.content);
                self.store.write(parsed.target, &current).await
            }
            MemoryWriteMode::Patch => {
                let Some(old) = parsed.old_text else {
                    return Ok(ToolOutput {
                        content: "old_text is required when mode='patch'".to_string(),
                        is_error: true,
                    });
                };
                self.store.patch(parsed.target, &old, &parsed.content).await
            }
        };

        match result {
            Ok(()) => {
                if let Some(files) = baseline
                    && let Err(e) =
                        record_memory_baseline(&self.profile_store, parsed.target, files)
                {
                    return Ok(ToolOutput {
                        content: e.to_string(),
                        is_error: true,
                    });
                }
                let origin = RevisionOrigin::tool("requested", ctx);
                if let Err(e) = record_memory_revision(
                    &self.profile_store,
                    self.store.layout(),
                    parsed.target,
                    "updated",
                    &origin,
                ) {
                    return Ok(ToolOutput {
                        content: e.to_string(),
                        is_error: true,
                    });
                }
                let updated = self.store.read(parsed.target).await?;
                let len = updated.chars().count();
                let recommended = self.store.recommended_chars_for(parsed.target);
                let note = if len > recommended {
                    format!(
                        " (warning: exceeds recommended {recommended} chars; consider keeping it concise)"
                    )
                } else {
                    String::new()
                };
                // Never log memory content — only which file changed and its size.
                let req_id = ctx.request_id.as_deref().unwrap_or("-");
                let run_id = ctx.run_id.as_deref().unwrap_or("-");
                let session_id = ctx.session_id.as_deref().unwrap_or("-");
                let user_id = ctx.user_id.as_deref().unwrap_or("-");
                let target_str = format!("{:?}", parsed.target);
                tracing::info!(
                    event = "memory.updated",
                    request_id = %req_id,
                    run_id = %run_id,
                    session_id = %session_id,
                    profile = %ctx.profile_slug,
                    user_id = %user_id,
                    target = %target_str,
                    chars = len,
                    actor = "tool",
                    "memory.updated"
                );
                Ok(ToolOutput {
                    content: format!("Updated {:?} ({len} chars).{note}", parsed.target),
                    is_error: false,
                })
            }
            Err(e) => Ok(ToolOutput {
                content: e.to_string(),
                is_error: true,
            }),
        }
    }
}
