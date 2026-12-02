use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use zhermex_core::traits::{ContentPart, Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::ProfileStore;

pub struct SessionSearchTool {
    store: ProfileStore,
}

impl SessionSearchTool {
    pub fn new(store: ProfileStore) -> Self {
        Self { store }
    }
}

#[derive(Deserialize)]
struct SessionSearchArgs {
    query: String,
    limit: Option<i64>,
}

#[async_trait]
impl Tool for SessionSearchTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "session_search".to_string(),
            description: "Full-text search (SQLite FTS5) across past conversation sessions in the active profile.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search keywords or phrase" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "Max hits (default 10)" }
                },
                "required": ["query"]
            }),
        }
    }

    async fn execute(&self, _ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: SessionSearchArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid session_search args: {e}")))?;
        let query = parsed.query.trim();
        if query.is_empty() {
            return Ok(ToolOutput {
                content: "query must not be empty".to_string(),
                is_error: true,
            });
        }
        let limit = parsed.limit.unwrap_or(10).clamp(1, 50);

        match self.store.search_messages_fts(query, limit) {
            Ok(hits) if hits.is_empty() => Ok(ToolOutput {
                content: format!("No past sessions matched '{query}'."),
                is_error: false,
            }),
            Ok(hits) => {
                let mut lines = Vec::with_capacity(hits.len());
                for hit in hits {
                    let title = self
                        .store
                        .get_session(&hit.session_id)
                        .ok()
                        .flatten()
                        .map(|s| s.title)
                        .unwrap_or_else(|| "Untitled".to_string());
                    lines.push(format!(
                        "- session `{}` ({title}): {}",
                        hit.session_id, hit.snippet
                    ));
                }
                Ok(ToolOutput {
                    content: lines.join("\n"),
                    is_error: false,
                })
            }
            Err(e) => Ok(ToolOutput {
                content: format!("Search error: {e}"),
                is_error: true,
            }),
        }
    }
}

pub struct SessionReadTool {
    store: ProfileStore,
}

impl SessionReadTool {
    pub fn new(store: ProfileStore) -> Self {
        Self { store }
    }
}

#[derive(Deserialize)]
struct SessionReadArgs {
    session_id: String,
    limit: Option<usize>,
}

#[async_trait]
impl Tool for SessionReadTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "session_read".to_string(),
            description: "Read messages from a past session found via session_search.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "string", "description": "Target session ID" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Max recent messages to return (default 30)" }
                },
                "required": ["session_id"]
            }),
        }
    }

    async fn execute(&self, _ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: SessionReadArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid session_read args: {e}")))?;

        let Some(session) = self.store.get_session(&parsed.session_id)? else {
            return Ok(ToolOutput {
                content: format!("Session '{}' not found.", parsed.session_id),
                is_error: true,
            });
        };

        let messages = self.store.list_messages(&parsed.session_id)?;
        let limit = parsed.limit.unwrap_or(30).clamp(1, 100);
        let slice = if messages.len() > limit {
            &messages[messages.len() - limit..]
        } else {
            &messages[..]
        };

        let mut out = format!("Session: {} ({})\n\n", session.title, session.id);
        for msg in slice {
            let text: String = msg
                .parts
                .iter()
                .filter_map(|p| match p {
                    ContentPart::Text { text } => Some(text.as_str()),
                    ContentPart::ToolResult { content, .. } => Some(content.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n");
            out.push_str(&format!(
                "[{:?} @ {}]\n{text}\n\n",
                msg.role, msg.created_at
            ));
        }

        Ok(ToolOutput {
            content: out,
            is_error: false,
        })
    }
}
