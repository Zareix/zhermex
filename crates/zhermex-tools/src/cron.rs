use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use zhermex_core::traits::{Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::{
    CreateCronInput, CronNotifyPolicy, CronPayload, ProfileStore, UpdateCronInput,
};

pub type CronTriggerFn = Arc<dyn Fn(String, String) + Send + Sync>;

pub struct CronManageTool {
    profile_slug: String,
    store: ProfileStore,
    on_trigger: Option<CronTriggerFn>,
}

impl CronManageTool {
    pub fn new(
        profile_slug: String,
        store: ProfileStore,
        on_trigger: Option<CronTriggerFn>,
    ) -> Self {
        Self {
            profile_slug,
            store,
            on_trigger,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum CronAction {
    List,
    Create,
    Update,
    Delete,
    Pause,
    Resume,
    History,
    RunNow,
}

fn deserialize_double_option<'de, D, T>(
    deserializer: D,
) -> std::result::Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(deserializer)?))
}

#[derive(Deserialize)]
struct CronManageArgs {
    action: CronAction,
    id: Option<String>,
    name: Option<String>,
    schedule: Option<String>,
    timezone: Option<String>,
    kind: Option<String>,
    prompt: Option<String>,
    skills: Option<Vec<String>>,
    preflight: Option<String>,
    model_override: Option<String>,
    command: Option<String>,
    cwd: Option<String>,
    notify_policy: Option<CronNotifyPolicy>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    notifier_name: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    notify_group: Option<Option<String>>,
    hide_from_sessions: Option<bool>,
    enabled: Option<bool>,
    limit: Option<i64>,
    dry_run: Option<bool>,
    no_cleanup: Option<bool>,
    max_per_run: Option<usize>,
}

fn build_payload(
    args: &CronManageArgs,
    default_kind: Option<&str>,
    existing: Option<&CronPayload>,
) -> Result<CronPayload> {
    let kind = args
        .kind
        .as_deref()
        .or(default_kind)
        .unwrap_or("prompt")
        .trim();
    match kind {
        "script" => {
            let command = args.command.clone().unwrap_or_default();
            Ok(CronPayload::Script {
                command,
                cwd: args.cwd.clone().filter(|s| !s.trim().is_empty()),
            })
        }
        "prompt" => {
            let prompt = args.prompt.clone().unwrap_or_default();
            Ok(CronPayload::Prompt {
                prompt,
                skills: args.skills.clone().unwrap_or_default(),
                preflight: args.preflight.clone().filter(|s| !s.trim().is_empty()),
                model_override: args.model_override.clone().filter(|s| !s.trim().is_empty()),
            })
        }
        "code" => {
            let (prev_dry_run, prev_no_cleanup, prev_max) = match existing {
                Some(CronPayload::Code {
                    dry_run,
                    no_cleanup,
                    max_per_run,
                }) => (*dry_run, *no_cleanup, *max_per_run),
                _ => (false, false, None),
            };
            Ok(CronPayload::Code {
                dry_run: args.dry_run.unwrap_or(prev_dry_run),
                no_cleanup: args.no_cleanup.unwrap_or(prev_no_cleanup),
                max_per_run: args.max_per_run.or(prev_max),
            })
        }
        other => Err(ZhermexError::Validation(format!(
            "invalid cron kind '{other}' (expected 'prompt', 'script', or 'code')"
        ))),
    }
}

#[async_trait]
impl Tool for CronManageTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "cron_manage".to_string(),
            description: "List, create, update, pause, resume, delete, inspect history, or manually trigger scheduled crons ('prompt', zero-token 'script', or 'code' issue orchestration).".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["list", "create", "update", "delete", "pause", "resume", "history", "run_now"]
                    },
                    "id": { "type": "string", "description": "Cron ID (required for update/delete/pause/resume/history/run_now)" },
                    "name": { "type": "string", "description": "Human-readable name of the cron" },
                    "schedule": { "type": "string", "description": "5-field cron expression (e.g. '0 8 * * *' or '*/15 * * * *')" },
                    "timezone": { "type": "string", "description": "IANA timezone (e.g. 'Europe/Paris', default 'UTC')" },
                    "kind": { "type": "string", "enum": ["prompt", "script", "code"], "description": "prompt (agent run), script (shell command, 0 tokens), or code (scan/launch Code issues)" },
                    "prompt": { "type": "string", "description": "Prompt text for kind='prompt'" },
                    "skills": { "type": "array", "items": { "type": "string" }, "description": "Skill slugs pre-loaded for kind='prompt'" },
                    "preflight": { "type": "string", "description": "Optional shell preflight command for kind='prompt'; non-zero exit skips LLM run (0 tokens)" },
                    "model_override": { "type": "string", "description": "Optional model ID override for kind='prompt'" },
                    "command": { "type": "string", "description": "Shell command for kind='script'" },
                    "cwd": { "type": "string", "description": "Optional working directory for kind='script'" },
                    "dry_run": { "type": "boolean", "description": "For kind='code': simulate without launching issues or deleting branches" },
                    "no_cleanup": { "type": "boolean", "description": "For kind='code': skip remote branch cleanup" },
                    "max_per_run": { "type": "integer", "minimum": 1, "description": "For kind='code': max issues to launch per run" },
                    "notify_policy": { "type": "string", "enum": ["never", "on_error", "on_output", "always"] },
                    "notifier_name": { "type": ["string", "null"], "description": "Optional notifier name override (e.g. 'bark'). Pass null or '' on update to reset to default." },
                    "notify_group": { "type": ["string", "null"], "description": "Optional push notification group (e.g. 'Deals', default 'Zhermex Crons'). Pass null or '' on update to reset to default." },
                    "hide_from_sessions": { "type": "boolean", "description": "Hide this cron's output sessions from the sessions history (default false)" },
                    "enabled": { "type": "boolean" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "Max history rows (default 10)" }
                },
                "required": ["action"]
            }),
        }
    }

    async fn execute(&self, _ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: CronManageArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid cron_manage args: {e}")))?;

        match parsed.action {
            CronAction::List => {
                let crons = self.store.list_crons()?;
                Ok(ToolOutput {
                    content: serde_json::to_string_pretty(&crons).unwrap_or_else(|_| "[]".into()),
                    is_error: false,
                })
            }
            CronAction::Create => {
                let payload = build_payload(&parsed, None, None)?;
                let created = self.store.create_cron(CreateCronInput {
                    name: parsed.name.unwrap_or_default(),
                    enabled: parsed.enabled.unwrap_or(true),
                    schedule: parsed.schedule.unwrap_or_default(),
                    timezone: parsed.timezone.unwrap_or_else(|| "UTC".to_string()),
                    payload,
                    notify_policy: parsed.notify_policy.unwrap_or_default(),
                    notifier_name: parsed.notifier_name.flatten(),
                    notify_group: parsed.notify_group.flatten(),
                    hide_from_sessions: parsed.hide_from_sessions.unwrap_or(false),
                })?;
                Ok(ToolOutput {
                    content: serde_json::to_string_pretty(&created).unwrap_or_default(),
                    is_error: false,
                })
            }
            CronAction::Update => {
                let Some(id) = parsed.id.as_deref() else {
                    return Ok(ToolOutput {
                        content: "id is required for action='update'".to_string(),
                        is_error: true,
                    });
                };
                let existing_cron = self.store.get_cron(id)?;
                let payload = if parsed.kind.is_some()
                    || parsed.prompt.is_some()
                    || parsed.command.is_some()
                    || parsed.preflight.is_some()
                    || parsed.skills.is_some()
                    || parsed.dry_run.is_some()
                    || parsed.no_cleanup.is_some()
                    || parsed.max_per_run.is_some()
                {
                    let existing_kind = existing_cron.as_ref().map(|c| match &c.payload {
                        CronPayload::Script { .. } => "script".to_string(),
                        CronPayload::Prompt { .. } => "prompt".to_string(),
                        CronPayload::Code { .. } => "code".to_string(),
                    });
                    Some(build_payload(
                        &parsed,
                        existing_kind.as_deref(),
                        existing_cron.as_ref().map(|c| &c.payload),
                    )?)
                } else {
                    None
                };
                let updated = self.store.update_cron(
                    id,
                    UpdateCronInput {
                        name: parsed.name,
                        enabled: parsed.enabled,
                        schedule: parsed.schedule,
                        timezone: parsed.timezone,
                        payload,
                        notify_policy: parsed.notify_policy,
                        notifier_name: parsed.notifier_name,
                        notify_group: parsed.notify_group,
                        hide_from_sessions: parsed.hide_from_sessions,
                    },
                )?;
                match updated {
                    Some(c) => Ok(ToolOutput {
                        content: serde_json::to_string_pretty(&c).unwrap_or_default(),
                        is_error: false,
                    }),
                    None => Ok(ToolOutput {
                        content: format!("cron '{id}' not found"),
                        is_error: true,
                    }),
                }
            }
            CronAction::Pause | CronAction::Resume => {
                let Some(id) = parsed.id.as_deref() else {
                    return Ok(ToolOutput {
                        content: "id is required".to_string(),
                        is_error: true,
                    });
                };
                let enabled = matches!(parsed.action, CronAction::Resume);
                match self.store.update_cron(
                    id,
                    UpdateCronInput {
                        enabled: Some(enabled),
                        ..Default::default()
                    },
                )? {
                    Some(c) => Ok(ToolOutput {
                        content: serde_json::to_string_pretty(&c).unwrap_or_default(),
                        is_error: false,
                    }),
                    None => Ok(ToolOutput {
                        content: format!("cron '{id}' not found"),
                        is_error: true,
                    }),
                }
            }
            CronAction::Delete => {
                let Some(id) = parsed.id.as_deref() else {
                    return Ok(ToolOutput {
                        content: "id is required for action='delete'".to_string(),
                        is_error: true,
                    });
                };
                if self.store.delete_cron(id)? {
                    Ok(ToolOutput {
                        content: format!("Deleted cron '{id}'."),
                        is_error: false,
                    })
                } else {
                    Ok(ToolOutput {
                        content: format!("cron '{id}' not found"),
                        is_error: true,
                    })
                }
            }
            CronAction::History => {
                let Some(id) = parsed.id.as_deref() else {
                    return Ok(ToolOutput {
                        content: "id is required for action='history'".to_string(),
                        is_error: true,
                    });
                };
                let runs = self
                    .store
                    .list_cron_runs(id, parsed.limit.unwrap_or(10).clamp(1, 50))?;
                Ok(ToolOutput {
                    content: serde_json::to_string_pretty(&runs).unwrap_or_else(|_| "[]".into()),
                    is_error: false,
                })
            }
            CronAction::RunNow => {
                let Some(id) = parsed.id.as_deref() else {
                    return Ok(ToolOutput {
                        content: "id is required for action='run_now'".to_string(),
                        is_error: true,
                    });
                };
                if self.store.get_cron(id)?.is_none() {
                    return Ok(ToolOutput {
                        content: format!("cron '{id}' not found"),
                        is_error: true,
                    });
                }
                if let Some(cb) = &self.on_trigger {
                    cb(self.profile_slug.clone(), id.to_string());
                    Ok(ToolOutput {
                        content: format!("Triggered cron '{id}' in background."),
                        is_error: false,
                    })
                } else {
                    Ok(ToolOutput {
                        content: "Cron engine trigger callback is not attached.".to_string(),
                        is_error: true,
                    })
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use tokio_util::sync::CancellationToken;
    use zhermex_storage::CreateCronInput;

    #[tokio::test]
    async fn update_script_cron_without_kind_preserves_kind() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let created = store
            .create_cron(CreateCronInput {
                name: "nightly".to_string(),
                enabled: true,
                schedule: "0 3 * * *".to_string(),
                timezone: "UTC".to_string(),
                payload: CronPayload::Script {
                    command: "echo old".to_string(),
                    cwd: None,
                },
                notify_policy: CronNotifyPolicy::default(),
                notifier_name: None,
                notify_group: None,
                hide_from_sessions: false,
            })
            .unwrap();

        let tool = CronManageTool::new("default".to_string(), store.clone(), None);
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

        let out = tool
            .execute(
                &ctx,
                json!({"action": "update", "id": created.id, "command": "echo new"}),
            )
            .await
            .unwrap();
        assert!(!out.is_error, "{}", out.content);

        let updated = store.get_cron(&created.id).unwrap().unwrap();
        assert_eq!(
            updated.payload,
            CronPayload::Script {
                command: "echo new".to_string(),
                cwd: None,
            }
        );

        let set_group = tool
            .execute(
                &ctx,
                json!({"action": "update", "id": created.id, "notify_group": "Deals"}),
            )
            .await
            .unwrap();
        assert!(!set_group.is_error, "{}", set_group.content);
        assert_eq!(
            store
                .get_cron(&created.id)
                .unwrap()
                .unwrap()
                .notify_group
                .as_deref(),
            Some("Deals")
        );

        let clear_group = tool
            .execute(
                &ctx,
                json!({"action": "update", "id": created.id, "notify_group": null}),
            )
            .await
            .unwrap();
        assert!(!clear_group.is_error, "{}", clear_group.content);
        assert!(
            store
                .get_cron(&created.id)
                .unwrap()
                .unwrap()
                .notify_group
                .is_none()
        );
    }

    #[tokio::test]
    async fn update_code_cron_preserves_unspecified_flags() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let created = store
            .create_cron(CreateCronInput {
                name: "code-nightly".to_string(),
                enabled: true,
                schedule: "0 3 * * *".to_string(),
                timezone: "UTC".to_string(),
                payload: CronPayload::Code {
                    dry_run: true,
                    no_cleanup: true,
                    max_per_run: Some(2),
                },
                notify_policy: CronNotifyPolicy::default(),
                notifier_name: None,
                notify_group: None,
                hide_from_sessions: false,
            })
            .unwrap();
        let tool = CronManageTool::new("default".to_string(), store.clone(), None);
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

        let out = tool
            .execute(
                &ctx,
                json!({"action": "update", "id": created.id, "max_per_run": 5}),
            )
            .await
            .unwrap();
        assert!(!out.is_error, "{}", out.content);
        assert_eq!(
            store.get_cron(&created.id).unwrap().unwrap().payload,
            CronPayload::Code {
                dry_run: true,
                no_cleanup: true,
                max_per_run: Some(5),
            }
        );

        let out = tool
            .execute(
                &ctx,
                json!({"action": "update", "id": created.id, "dry_run": false}),
            )
            .await
            .unwrap();
        assert!(!out.is_error, "{}", out.content);
        assert_eq!(
            store.get_cron(&created.id).unwrap().unwrap().payload,
            CronPayload::Code {
                dry_run: false,
                no_cleanup: true,
                max_per_run: Some(5),
            }
        );
    }
}
