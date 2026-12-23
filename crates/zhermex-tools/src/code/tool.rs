use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::RwLock;
use zhermex_core::code::{BranchCleanupAction, CleanupReport, CodeLaunchOutcome, TierPreference};
use zhermex_core::config::{GlobalConfig, ProfileConfig, is_code_enabled};
use zhermex_core::profile::ProfileLayout;
use zhermex_core::secrets::SecretProvider;
use zhermex_core::traits::{Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::ProfileStore;

use super::build_code_engine;
use super::engine::{CleanupOptions, LaunchIssueOptions, RunCycleOptions};

/// Agent tool for scanning, launching, and cleaning up automated Code issues.
pub struct CodeIssuesTool {
    layout: ProfileLayout,
    global_cfg: Arc<RwLock<GlobalConfig>>,
    store: ProfileStore,
    secret_provider: Option<Arc<dyn SecretProvider>>,
}

impl CodeIssuesTool {
    pub fn new(
        layout: ProfileLayout,
        global_cfg: Arc<RwLock<GlobalConfig>>,
        store: ProfileStore,
        secret_provider: Option<Arc<dyn SecretProvider>>,
    ) -> Self {
        Self {
            layout,
            global_cfg,
            store,
            secret_provider,
        }
    }

    async fn unavailable(&self, content: String) -> ToolOutput {
        ToolOutput {
            content,
            is_error: true,
        }
    }
}

#[derive(Deserialize)]
struct CodeIssuesArgs {
    action: String,
    repo: Option<String>,
    issue_number: Option<u64>,
    tier: Option<String>,
    dry_run: Option<bool>,
    no_cleanup: Option<bool>,
    max_per_run: Option<usize>,
    force: Option<bool>,
}

fn parse_tier(raw: Option<&str>) -> Result<TierPreference> {
    match raw.unwrap_or("auto").trim().to_ascii_lowercase().as_str() {
        "" | "auto" => Ok(TierPreference::Auto),
        "low" => Ok(TierPreference::Low),
        "high" => Ok(TierPreference::High),
        other => Err(ZhermexError::Validation(format!(
            "invalid tier '{other}' (expected auto, low, or high)"
        ))),
    }
}

fn render_launch_outcome(outcome: &CodeLaunchOutcome) -> String {
    if outcome.status == "failed" {
        return format!(
            "❌ Launch failed [{}#{}]({}) — {} · `{}` · {}",
            outcome.repo,
            outcome.issue_number,
            outcome.issue_url,
            outcome.issue_title,
            outcome.tier.as_str(),
            outcome.error.as_deref().unwrap_or("unknown error")
        );
    }
    let prefix = if outcome.dry_run {
        "Would launch"
    } else {
        "Launched"
    };
    let mut line = format!(
        "{prefix} [{}#{}]({}) — {} · `{}` · {} msg",
        outcome.repo,
        outcome.issue_number,
        outcome.issue_url,
        outcome.issue_title,
        outcome.tier.as_str(),
        outcome.human_comments_count
    );
    if outcome.is_relaunch {
        line.push_str(" · 🔁 relance");
    }
    if let Some(thread_url) = outcome.thread_url.as_deref().filter(|s| !s.is_empty()) {
        let label = outcome
            .thread_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("thread");
        line.push_str(&format!(" · [{label}]({thread_url})"));
    } else if let Some(thread_id) = outcome.thread_id.as_deref().filter(|s| !s.is_empty()) {
        line.push_str(&format!(" · `{thread_id}`"));
    }
    line
}

fn render_cleanup_report(report: &CleanupReport) -> String {
    if report.mode == "off" {
        return "Branch cleanup is off (code.cleanup.mode = off).".to_string();
    }
    let mut lines = vec![format!(
        "Cleanup branches ({}): {} deleted, {} would delete, {} errors",
        report.mode, report.deleted_count, report.would_delete_count, report.error_count
    )];
    if report.entries.is_empty() {
        lines.push("No managed branches matched cleanup rules.".to_string());
        return lines.join("\n");
    }
    for entry in &report.entries {
        let action = match entry.action {
            BranchCleanupAction::Deleted => "deleted",
            BranchCleanupAction::WouldDelete => "would delete",
            BranchCleanupAction::Error => "error",
        };
        let mut line = format!(
            "- [{action}] {}: `{}` — {}",
            entry.repo, entry.branch, entry.reason
        );
        if let Some(err) = entry.error.as_deref() {
            line.push_str(&format!(" ({err})"));
        }
        lines.push(line);
    }
    lines.join("\n")
}

#[async_trait]
impl Tool for CodeIssuesTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "code_issues".to_string(),
            description: "Inspect and orchestrate the Code issue pipeline configured in profile.yaml (`code.repos`) and global integrations. \
Actions: 'list' (scan and show evaluated open issues), 'run' (auto-launch eligible issues across repos and clean up stale branches; supports dry_run, no_cleanup, max_per_run), \
'launch' (manually launch a single issue by repo + issue_number; supports tier, dry_run, force), 'cleanup' (delete stale managed branches; supports dry_run)."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["list", "run", "launch", "cleanup"],
                        "description": "Operation to perform"
                    },
                    "repo": {
                        "type": "string",
                        "description": "Repository filter (`owner/name`) for list/run/cleanup, or target repository for launch"
                    },
                    "issue_number": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Issue number (required for action='launch')"
                    },
                    "tier": {
                        "type": "string",
                        "enum": ["auto", "low", "high"],
                        "description": "Tier override for action='launch' (default 'auto')"
                    },
                    "dry_run": {
                        "type": "boolean",
                        "description": "Simulate without launching issues or deleting branches"
                    },
                    "no_cleanup": {
                        "type": "boolean",
                        "description": "For action='run': skip remote branch cleanup"
                    },
                    "max_per_run": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "For action='run': max issues to launch in this cycle"
                    },
                    "force": {
                        "type": "boolean",
                        "description": "For action='launch': launch even if the issue already has an open PR"
                    }
                },
                "required": ["action"]
            }),
        }
    }

    async fn execute(&self, _ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: CodeIssuesArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid code_issues args: {e}")))?;

        let global = self.global_cfg.read().await.clone();
        let profile = ProfileConfig::load_or_create(&self.layout.config_path())?;
        if !is_code_enabled(&global, &profile) {
            let mut reasons = Vec::new();
            if !global.integrations.is_code_configured() {
                reasons.push(
                    "Code integrations are not configured (set integrations.github.token and \
integrations.t3_code.url/token in config.yaml)"
                        .to_string(),
                );
            }
            if profile.code.repos.is_empty() {
                reasons.push("code.repos is empty in profile.yaml".to_string());
            }
            return Ok(self
                .unavailable(format!("Code tool unavailable: {}", reasons.join("; ")))
                .await);
        }
        let engine = match build_code_engine(
            &global,
            &profile,
            self.store.clone(),
            self.secret_provider.as_deref(),
        )
        .await
        {
            Ok(engine) => engine,
            Err(err) => {
                return Ok(self
                    .unavailable(format!("Code tool unavailable: {err}"))
                    .await);
            }
        };

        match parsed.action.trim().to_ascii_lowercase().as_str() {
            "list" => {
                let (issues, errors) = engine.scan_repos(parsed.repo.as_deref()).await?;
                let mut content = if issues.is_empty() {
                    "No open issues found.".to_string()
                } else {
                    let mut lines = vec![
                        "| Issue | Projet | Tier | Statut | Commentaires |".to_string(),
                        "| --- | --- | --- | --- | --- |".to_string(),
                    ];
                    for issue in &issues {
                        let title = issue.title.replace('|', "\\|");
                        let status = match issue.status_reason.as_deref() {
                            Some(reason) => {
                                format!("{} ({reason})", issue.status.as_str())
                            }
                            None => issue.status.as_str().to_string(),
                        };
                        lines.push(format!(
                            "| [{}#{}]({}) — {title} | {} | {} | {status} | {} |",
                            issue.repo,
                            issue.number,
                            issue.url,
                            issue.t3_project,
                            issue.tier.as_str(),
                            issue.human_comments_count
                        ));
                    }
                    lines.join("\n")
                };
                if !errors.is_empty() {
                    content.push_str("\n\n## Erreurs scan\n");
                    for err in errors {
                        content.push_str(&format!("\n- {err}"));
                    }
                }
                Ok(ToolOutput {
                    content,
                    is_error: false,
                })
            }
            "run" => {
                let report = engine
                    .run_cycle(RunCycleOptions {
                        dry_run: parsed.dry_run.unwrap_or(false),
                        no_cleanup: parsed.no_cleanup.unwrap_or(false),
                        max_per_run: parsed.max_per_run,
                        repo_filter: parsed.repo.clone(),
                        tier_override: parse_tier(parsed.tier.as_deref())?,
                    })
                    .await?;
                let content = if report.markdown.trim().is_empty() {
                    if report.dry_run {
                        "Dry-run completed: nothing to report.".to_string()
                    } else {
                        "No code action needed.".to_string()
                    }
                } else {
                    report.markdown.clone()
                };
                Ok(ToolOutput {
                    content,
                    is_error: false,
                })
            }
            "launch" => {
                let repo = parsed
                    .repo
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        ZhermexError::Validation(
                            "'repo' is required for action='launch'".to_string(),
                        )
                    })?
                    .to_string();
                let issue_number = parsed.issue_number.ok_or_else(|| {
                    ZhermexError::Validation(
                        "'issue_number' is required for action='launch'".to_string(),
                    )
                })?;
                let tier = parse_tier(parsed.tier.as_deref())?;
                let outcome = engine
                    .launch_issue(LaunchIssueOptions {
                        repo,
                        issue_number,
                        tier,
                        dry_run: parsed.dry_run.unwrap_or(false),
                        force: parsed.force.unwrap_or(false),
                    })
                    .await?;
                Ok(ToolOutput {
                    content: render_launch_outcome(&outcome),
                    is_error: outcome.status == "failed",
                })
            }
            "cleanup" => {
                let report = engine
                    .cleanup_branches(CleanupOptions {
                        force_dry_run: parsed.dry_run.unwrap_or(false),
                        repo_filter: parsed.repo.clone(),
                    })
                    .await?;
                Ok(ToolOutput {
                    content: render_cleanup_report(&report),
                    is_error: false,
                })
            }
            other => Err(ZhermexError::Validation(format!(
                "invalid code_issues action '{other}' (expected list, run, launch, or cleanup)"
            ))),
        }
    }
}
