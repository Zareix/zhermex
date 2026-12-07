use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use zhermex_core::traits::{ContentPart, Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::ProfileStore;

const MAX_SESSION_TITLE_CHARS: usize = 120;

/// Optional server-side lifecycle hook so agent-initiated session changes
/// propagate live over SSE and safely cancel active runs before deletion.
#[async_trait]
pub trait SessionLifecycleHook: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    async fn on_session_updated(
        &self,
        profile_slug: &str,
        current_session_id: Option<&str>,
        run_id: Option<&str>,
        target_session_id: &str,
        title: Option<String>,
        archived: Option<bool>,
        model_override: Option<Option<String>>,
    );

    async fn before_session_deleted(
        &self,
        profile_slug: &str,
        current_session_id: Option<&str>,
        run_id: Option<&str>,
        target_session_id: &str,
        is_current: bool,
    );
}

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
                // One batched lookup for all hit sessions instead of an N+1.
                let session_ids: Vec<String> = hits.iter().map(|h| h.session_id.clone()).collect();
                let sessions = self
                    .store
                    .get_sessions_by_ids(&session_ids)
                    .unwrap_or_default();
                let mut lines = Vec::with_capacity(hits.len());
                for hit in hits {
                    let title = sessions
                        .get(&hit.session_id)
                        .map(|s| s.title.clone())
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
            description: "Read messages from a past session found via session_search or session_manage(action='list').".to_string(),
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

pub struct SessionManageTool {
    store: ProfileStore,
    hook: Option<Arc<dyn SessionLifecycleHook>>,
    /// Profile `uploads/` dir, so deleted sessions don't leak attachment files
    /// on disk (mirrors the server's DELETE /sessions route).
    uploads_dir: Option<PathBuf>,
}

impl SessionManageTool {
    pub fn new(
        store: ProfileStore,
        hook: Option<Arc<dyn SessionLifecycleHook>>,
        uploads_dir: Option<PathBuf>,
    ) -> Self {
        Self {
            store,
            hook,
            uploads_dir,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum SessionAction {
    Current,
    List,
    Create,
    Rename,
    Archive,
    Unarchive,
    SetModel,
    Delete,
}

#[derive(Deserialize)]
struct SessionManageArgs {
    action: SessionAction,
    session_id: Option<String>,
    title: Option<String>,
    model: Option<String>,
    limit: Option<i64>,
    include_crons: Option<bool>,
    include_archived: Option<bool>,
}

fn resolve_target_session_id<'a>(
    arg_id: Option<&'a str>,
    ctx: &'a ToolContext,
) -> std::result::Result<String, String> {
    if let Some(id) = arg_id.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(id.to_string());
    }
    ctx.session_id
        .clone()
        .ok_or_else(|| "session_id is required when no active session context is set".to_string())
}

fn clean_title(raw: &str) -> String {
    let normalized = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = normalized.trim();
    if trimmed.chars().count() <= MAX_SESSION_TITLE_CHARS {
        trimmed.to_string()
    } else {
        trimmed
            .chars()
            .take(MAX_SESSION_TITLE_CHARS)
            .collect::<String>()
            .trim_end()
            .to_string()
    }
}

#[async_trait]
impl Tool for SessionManageTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "session_manage".to_string(),
            description: "Inspect and manage conversation threads/sessions in the active profile: inspect current thread, list threads, create a new thread, rename, archive/unarchive, change model override, or delete a thread. Omit session_id to target the current thread.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["current", "list", "create", "rename", "archive", "unarchive", "set_model", "delete"],
                        "description": "Operation to perform on a thread/session"
                    },
                    "session_id": {
                        "type": "string",
                        "description": "Target thread/session ID. Omit to act on the current thread (for rename, archive, unarchive, set_model, delete)."
                    },
                    "title": {
                        "type": "string",
                        "description": "New thread title (required for rename; optional for create)"
                    },
                    "model": {
                        "type": "string",
                        "description": "Model ID override for set_model or create. Pass empty string or omit in set_model to reset to profile default."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 100,
                        "description": "Max threads to return for list (default 20)"
                    },
                    "include_crons": {
                        "type": "boolean",
                        "description": "Include cron-originated sessions in list (default false)"
                    },
                    "include_archived": {
                        "type": "boolean",
                        "description": "Include archived threads in list (default false)"
                    }
                },
                "required": ["action"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: SessionManageArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid session_manage args: {e}")))?;

        match parsed.action {
            SessionAction::Current => {
                let target_id = match resolve_target_session_id(parsed.session_id.as_deref(), ctx) {
                    Ok(id) => id,
                    Err(msg) => {
                        return Ok(ToolOutput {
                            content: msg,
                            is_error: true,
                        });
                    }
                };
                let Some(session) = self.store.get_session(&target_id)? else {
                    return Ok(ToolOutput {
                        content: format!("Session '{target_id}' not found."),
                        is_error: true,
                    });
                };
                let msg_count = self.store.count_messages(&target_id)?;
                let model = session
                    .model_override
                    .as_deref()
                    .unwrap_or("(profile default)");
                Ok(ToolOutput {
                    content: format!(
                        "id: {}\ntitle: {}\nsource: {}\narchived: {}\nmodel_override: {}\nmessages: {}\nhas_summary: {}\ncreated_at: {}\nupdated_at: {}",
                        session.id,
                        session.title,
                        session.source,
                        session.archived,
                        model,
                        msg_count,
                        session.summary.is_some(),
                        session.created_at,
                        session.updated_at,
                    ),
                    is_error: false,
                })
            }

            SessionAction::List => {
                let limit = parsed.limit.unwrap_or(20).clamp(1, 100);
                let include_crons = parsed.include_crons.unwrap_or(false);
                let include_archived = parsed.include_archived.unwrap_or(false);
                let sessions =
                    self.store
                        .list_sessions_filtered(limit, include_crons, include_archived)?;
                if sessions.is_empty() {
                    return Ok(ToolOutput {
                        content: "No sessions found.".to_string(),
                        is_error: false,
                    });
                }

                let mut lines = Vec::with_capacity(sessions.len());
                for s in sessions {
                    let is_cur = ctx.session_id.as_deref() == Some(s.id.as_str());
                    let mut flags = Vec::new();
                    if is_cur {
                        flags.push("current");
                    }
                    if s.archived {
                        flags.push("archived");
                    }
                    if s.source == "cron" {
                        flags.push("cron");
                    }
                    let badge = if flags.is_empty() {
                        String::new()
                    } else {
                        format!(" [{}]", flags.join(", "))
                    };
                    lines.push(format!(
                        "- `{}` — {}{} (updated {})",
                        s.id, s.title, badge, s.updated_at
                    ));
                }
                Ok(ToolOutput {
                    content: lines.join("\n"),
                    is_error: false,
                })
            }

            SessionAction::Create => {
                let title = parsed
                    .title
                    .as_deref()
                    .map(clean_title)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "New chat".to_string());
                let mut created = self.store.create_session(&title, "chat")?;
                let model_opt = parsed
                    .model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if let Some(model) = model_opt
                    && let Some(updated) =
                        self.store
                            .update_session(&created.id, None, None, Some(Some(model)))?
                {
                    created = updated;
                }
                if let Some(hook) = &self.hook {
                    hook.on_session_updated(
                        &ctx.profile_slug,
                        ctx.session_id.as_deref(),
                        ctx.run_id.as_deref(),
                        &created.id,
                        Some(created.title.clone()),
                        Some(created.archived),
                        created.model_override.clone().map(Some),
                    )
                    .await;
                }
                Ok(ToolOutput {
                    content: format!(
                        "Created session `{}` with title \"{}\".",
                        created.id, created.title
                    ),
                    is_error: false,
                })
            }

            SessionAction::Rename => {
                let target_id = match resolve_target_session_id(parsed.session_id.as_deref(), ctx) {
                    Ok(id) => id,
                    Err(msg) => {
                        return Ok(ToolOutput {
                            content: msg,
                            is_error: true,
                        });
                    }
                };
                let title = parsed.title.as_deref().map(clean_title).unwrap_or_default();
                if title.is_empty() {
                    return Ok(ToolOutput {
                        content: "title is required and must not be empty for action='rename'."
                            .to_string(),
                        is_error: true,
                    });
                }
                let Some(updated) =
                    self.store
                        .update_session(&target_id, Some(&title), None, None)?
                else {
                    return Ok(ToolOutput {
                        content: format!("Session '{target_id}' not found."),
                        is_error: true,
                    });
                };
                if let Some(hook) = &self.hook {
                    hook.on_session_updated(
                        &ctx.profile_slug,
                        ctx.session_id.as_deref(),
                        ctx.run_id.as_deref(),
                        &updated.id,
                        Some(updated.title.clone()),
                        None,
                        None,
                    )
                    .await;
                }
                Ok(ToolOutput {
                    content: format!("Renamed session `{}` to \"{}\".", updated.id, updated.title),
                    is_error: false,
                })
            }

            SessionAction::Archive | SessionAction::Unarchive => {
                let archived = matches!(parsed.action, SessionAction::Archive);
                let target_id = match resolve_target_session_id(parsed.session_id.as_deref(), ctx) {
                    Ok(id) => id,
                    Err(msg) => {
                        return Ok(ToolOutput {
                            content: msg,
                            is_error: true,
                        });
                    }
                };
                let Some(updated) =
                    self.store
                        .update_session(&target_id, None, Some(archived), None)?
                else {
                    return Ok(ToolOutput {
                        content: format!("Session '{target_id}' not found."),
                        is_error: true,
                    });
                };
                if let Some(hook) = &self.hook {
                    hook.on_session_updated(
                        &ctx.profile_slug,
                        ctx.session_id.as_deref(),
                        ctx.run_id.as_deref(),
                        &updated.id,
                        None,
                        Some(archived),
                        None,
                    )
                    .await;
                }
                let verb = if archived { "Archived" } else { "Unarchived" };
                Ok(ToolOutput {
                    content: format!("{verb} session `{}` (\"{}\").", updated.id, updated.title),
                    is_error: false,
                })
            }

            SessionAction::SetModel => {
                let target_id = match resolve_target_session_id(parsed.session_id.as_deref(), ctx) {
                    Ok(id) => id,
                    Err(msg) => {
                        return Ok(ToolOutput {
                            content: msg,
                            is_error: true,
                        });
                    }
                };
                let next_model = parsed
                    .model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let Some(updated) =
                    self.store
                        .update_session(&target_id, None, None, Some(next_model))?
                else {
                    return Ok(ToolOutput {
                        content: format!("Session '{target_id}' not found."),
                        is_error: true,
                    });
                };
                if let Some(hook) = &self.hook {
                    hook.on_session_updated(
                        &ctx.profile_slug,
                        ctx.session_id.as_deref(),
                        ctx.run_id.as_deref(),
                        &updated.id,
                        None,
                        None,
                        Some(updated.model_override.clone()),
                    )
                    .await;
                }
                let msg = match updated.model_override.as_deref() {
                    Some(m) => format!("Set model override for session `{}` to `{m}`.", updated.id),
                    None => format!(
                        "Cleared model override for session `{}` (reverted to profile default).",
                        updated.id
                    ),
                };
                Ok(ToolOutput {
                    content: msg,
                    is_error: false,
                })
            }

            SessionAction::Delete => {
                let target_id = match resolve_target_session_id(parsed.session_id.as_deref(), ctx) {
                    Ok(id) => id,
                    Err(msg) => {
                        return Ok(ToolOutput {
                            content: msg,
                            is_error: true,
                        });
                    }
                };
                let Some(existing) = self.store.get_session(&target_id)? else {
                    return Ok(ToolOutput {
                        content: format!("Session '{target_id}' not found."),
                        is_error: true,
                    });
                };
                let is_current = ctx.session_id.as_deref() == Some(target_id.as_str());
                if let Some(hook) = &self.hook {
                    hook.before_session_deleted(
                        &ctx.profile_slug,
                        ctx.session_id.as_deref(),
                        ctx.run_id.as_deref(),
                        &target_id,
                        is_current,
                    )
                    .await;
                }
                // Fetch attachment names BEFORE deletion: the FK sets
                // `session_id` to NULL on delete, losing the linkage.
                let storage_names = self
                    .store
                    .list_session_attachment_storage_names(&target_id)
                    .unwrap_or_default();
                let deleted = self.store.delete_session(&target_id)?;
                if !deleted {
                    return Ok(ToolOutput {
                        content: format!("Session '{target_id}' could not be deleted."),
                        is_error: true,
                    });
                }
                // Best-effort removal of the session's attachment files from disk.
                if let Some(dir) = &self.uploads_dir {
                    for name in storage_names {
                        if let Err(err) = tokio::fs::remove_file(dir.join(&name)).await
                            && err.kind() != std::io::ErrorKind::NotFound
                        {
                            tracing::warn!(
                                error = %err,
                                session_id = %target_id,
                                "failed to remove session attachment file"
                            );
                        }
                    }
                }
                Ok(ToolOutput {
                    content: format!(
                        "Deleted session `{}` (\"{}\").",
                        existing.id, existing.title
                    ),
                    is_error: false,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tempfile::tempdir;
    use tokio_util::sync::CancellationToken;

    use super::*;

    struct RecordingHook {
        events: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl SessionLifecycleHook for RecordingHook {
        async fn on_session_updated(
            &self,
            _profile_slug: &str,
            _current_session_id: Option<&str>,
            _run_id: Option<&str>,
            target_session_id: &str,
            title: Option<String>,
            archived: Option<bool>,
            model_override: Option<Option<String>>,
        ) {
            self.events.lock().unwrap().push(format!(
                "updated:{target_session_id}:title={title:?}:archived={archived:?}:model={model_override:?}"
            ));
        }

        async fn before_session_deleted(
            &self,
            _profile_slug: &str,
            _current_session_id: Option<&str>,
            _run_id: Option<&str>,
            target_session_id: &str,
            is_current: bool,
        ) {
            self.events
                .lock()
                .unwrap()
                .push(format!("deleted:{target_session_id}:current={is_current}"));
        }
    }

    #[tokio::test]
    async fn session_manage_supports_full_thread_lifecycle() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let current = store.create_session("New chat", "chat").unwrap();
        let other = store.create_session("Old topic", "chat").unwrap();

        let hook = Arc::new(RecordingHook {
            events: Mutex::new(Vec::new()),
        });
        let tool = SessionManageTool::new(store.clone(), Some(hook.clone()), None);
        let ctx = ToolContext {
            profile_slug: "default".to_string(),
            workspace_dir: dir.path().to_path_buf(),
            session_id: Some(current.id.clone()),
            run_id: Some("run-1".to_string()),
            request_id: None,
            user_id: None,
            cancel: CancellationToken::new(),
            on_output: None,
        };

        // Rename current thread (omitting session_id)
        let out = tool
            .execute(
                &ctx,
                json!({ "action": "rename", "title": "  Rust   Thread Tools  " }),
            )
            .await
            .unwrap();
        assert!(!out.is_error);
        assert_eq!(
            store.get_session(&current.id).unwrap().unwrap().title,
            "Rust Thread Tools"
        );

        // Set model override on current thread
        let out = tool
            .execute(
                &ctx,
                json!({ "action": "set_model", "model": "openai/gpt-5" }),
            )
            .await
            .unwrap();
        assert!(!out.is_error);
        assert_eq!(
            store
                .get_session(&current.id)
                .unwrap()
                .unwrap()
                .model_override
                .as_deref(),
            Some("openai/gpt-5")
        );

        // Inspect current
        let out = tool
            .execute(&ctx, json!({ "action": "current" }))
            .await
            .unwrap();
        assert!(!out.is_error);
        assert!(out.content.contains("title: Rust Thread Tools"));
        assert!(out.content.contains("model_override: openai/gpt-5"));

        // Archive & list archived
        let out = tool
            .execute(&ctx, json!({ "action": "archive", "session_id": other.id }))
            .await
            .unwrap();
        assert!(!out.is_error);
        let list_default = tool
            .execute(&ctx, json!({ "action": "list" }))
            .await
            .unwrap();
        assert!(!list_default.content.contains(&other.id));
        let list_all = tool
            .execute(&ctx, json!({ "action": "list", "include_archived": true }))
            .await
            .unwrap();
        assert!(list_all.content.contains(&other.id));
        assert!(list_all.content.contains("[archived]"));

        // Delete other thread
        let out = tool
            .execute(&ctx, json!({ "action": "delete", "session_id": other.id }))
            .await
            .unwrap();
        assert!(!out.is_error);
        assert!(store.get_session(&other.id).unwrap().is_none());

        let recorded = hook.events.lock().unwrap();
        assert!(recorded.iter().any(|e| e.starts_with(&format!(
            "updated:{}:title=Some(\"Rust Thread Tools\")",
            current.id
        ))));
        assert!(
            recorded
                .iter()
                .any(|e| e == &format!("deleted:{}:current=false", other.id))
        );
    }
}
