use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use regex::Regex;
use zhermex_core::code::{
    BranchCleanupAction, BranchCleanupEntry, CleanupReport, CodeCycleReport, CodeIssueStatus,
    CodeLaunchOutcome, CodeTier, CodeTracker, CodeWorker, EvaluatedIssue, TierPreference,
    TrackedBranch, TrackedIssue, TrackedOpenPr, TrackedPrState, TrackedPullRequestSummary,
    TrackedRepoSnapshot, WorkerLaunchRequest,
};
use zhermex_core::config::{CodeCleanupMode, CodeRepoConfig, ProfileCodeConfig};
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::{CodeIssueLaunchRecord, ProfileStore, UpsertCodeLaunchInput};

use super::prompt::build_issue_prompt;

static CLOSING_REF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?)\s+#(\d+)").expect("valid regex")
});

/// Options for manually launching a single issue.
#[derive(Debug, Clone, Default)]
pub struct LaunchIssueOptions {
    pub repo: String,
    pub issue_number: u64,
    pub tier: TierPreference,
    pub dry_run: bool,
    pub force: bool,
}

/// Options for a remote branch cleanup pass.
#[derive(Debug, Clone, Default)]
pub struct CleanupOptions {
    pub force_dry_run: bool,
    pub repo_filter: Option<String>,
}

/// Options for an automated scan/launch/cleanup cycle.
#[derive(Debug, Clone, Default)]
pub struct RunCycleOptions {
    pub dry_run: bool,
    pub no_cleanup: bool,
    pub max_per_run: Option<usize>,
    pub repo_filter: Option<String>,
    pub tier_override: TierPreference,
}

/// Tracker- and worker-agnostic orchestrator for tracked code issues.
pub struct CodeEngine {
    pub tracker: Arc<dyn CodeTracker>,
    pub worker: Arc<dyn CodeWorker>,
    pub store: ProfileStore,
    pub config: ProfileCodeConfig,
}

impl CodeEngine {
    pub fn new(
        tracker: Arc<dyn CodeTracker>,
        worker: Arc<dyn CodeWorker>,
        store: ProfileStore,
        config: ProfileCodeConfig,
    ) -> Self {
        Self {
            tracker,
            worker,
            store,
            config,
        }
    }

    pub async fn scan_repos(
        &self,
        repo_filter: Option<&str>,
    ) -> Result<(Vec<EvaluatedIssue>, Vec<String>)> {
        let now = Utc::now();
        let mut issues_out = Vec::new();
        let mut repo_errors = Vec::new();
        for repo_cfg in &self.config.repos {
            if !matches_repo_filter(repo_cfg, repo_filter) {
                continue;
            }
            let snapshot = match self.tracker.scan_repo(&repo_cfg.repo).await {
                Ok(snapshot) => snapshot,
                Err(err) => {
                    repo_errors.push(format!("{}: {err}", repo_cfg.repo));
                    continue;
                }
            };
            let launches = self.store.list_code_issue_launches(Some(&repo_cfg.repo))?;
            let mut by_number: HashMap<u64, CodeIssueLaunchRecord> = HashMap::new();
            for launch in launches {
                by_number.entry(launch.issue_number).or_insert(launch);
            }
            for issue in &snapshot.issues {
                if is_renovate_dependency_dashboard(issue) {
                    continue;
                }
                let launch = by_number.get(&issue.number);
                issues_out.push(self.evaluate_issue(repo_cfg, &snapshot, issue, launch, now));
            }
        }
        Ok((issues_out, repo_errors))
    }

    pub fn evaluate_issue(
        &self,
        repo_cfg: &CodeRepoConfig,
        snapshot: &TrackedRepoSnapshot,
        issue: &TrackedIssue,
        launch: Option<&CodeIssueLaunchRecord>,
        now: DateTime<Utc>,
    ) -> EvaluatedIssue {
        let base_ref = repo_cfg
            .base_ref
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("origin/{}", snapshot.default_branch));
        let tier = resolve_tier(&self.config, &issue.labels);
        let model = match tier {
            CodeTier::High => self.config.models.high.clone(),
            CodeTier::Low => self.config.models.low.clone(),
        };
        let associated_pr = find_open_pr(issue, snapshot);
        let launched_at_dt = launch
            .and_then(|l| parse_ts(Some(&l.launched_at)).or_else(|| parse_ts(Some(&l.updated_at))));
        let newer_comment = launch.is_some()
            && launched_at_dt.is_some_and(|at| {
                issue
                    .last_human_comment
                    .as_ref()
                    .is_some_and(|comment| comment.created_at > at)
            });
        let is_relaunch = launch.is_some() && newer_comment;
        let retry_after_days = self.config.retry_after_days;

        let (status, status_reason) = if issue.author_is_bot {
            (CodeIssueStatus::Skipped, Some("Opened by bot".to_string()))
        } else if let Some(label) = matched_skip_label(&self.config, &issue.labels) {
            (CodeIssueStatus::Skipped, Some(format!("Label: {label}")))
        } else if !issue.blocked_by_open.is_empty() {
            let blocked = issue
                .blocked_by_open
                .iter()
                .map(|n| format!("#{n}"))
                .collect::<Vec<_>>()
                .join(", ");
            (
                CodeIssueStatus::Blocked,
                Some(format!("Blocked by {blocked}")),
            )
        } else if let Some(pr) = associated_pr {
            (
                CodeIssueStatus::PrOpen,
                Some(format!("PR #{} open", pr.number)),
            )
        } else if let Some(launch) = launch {
            if launch.status == "failed" {
                (
                    CodeIssueStatus::Failed,
                    Some(
                        launch
                            .error
                            .clone()
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| "Launch failed".to_string()),
                    ),
                )
            } else {
                let cooldown_expired = match launched_at_dt {
                    Some(at) => {
                        now.signed_duration_since(at) >= Duration::days(retry_after_days as i64)
                    }
                    None => true,
                };
                if newer_comment {
                    (
                        CodeIssueStatus::RelaunchDue,
                        Some("New human comment since last launch".to_string()),
                    )
                } else if !cooldown_expired {
                    (
                        CodeIssueStatus::Launched,
                        Some(format!("Launched within {retry_after_days}d cooldown")),
                    )
                } else {
                    (
                        CodeIssueStatus::Eligible,
                        Some(format!("Cooldown elapsed ({retry_after_days}d)")),
                    )
                }
            }
        } else {
            (CodeIssueStatus::Eligible, None)
        };

        let thread_url = launch.and_then(|l| {
            let env = l.environment_id.as_deref()?.trim();
            let thread = l.thread_id.as_deref()?.trim();
            if env.is_empty() || thread.is_empty() {
                None
            } else {
                self.worker.build_session_url(env, thread)
            }
        });
        let last_human_comment = issue.last_human_comment.as_ref();

        EvaluatedIssue {
            repo: snapshot.repo.clone(),
            t3_project: repo_cfg.t3_project.clone(),
            base_ref,
            number: issue.number,
            title: issue.title.clone(),
            url: issue.url.clone(),
            author: issue.author.clone(),
            labels: issue.labels.clone(),
            status,
            status_reason,
            tier,
            model,
            human_comments_count: issue.human_comments_count,
            last_human_comment_author: last_human_comment.map(|c| c.author.clone()),
            last_human_comment_at: last_human_comment.map(|c| format_ts(c.created_at)),
            open_pr_number: associated_pr.map(|pr| pr.number),
            open_pr_url: associated_pr.map(|pr| pr.url.clone()),
            blocked_by: issue.blocked_by_open.clone(),
            launched_at: launch.map(|l| l.launched_at.clone()),
            launch_count: launch.map(|l| l.launch_count).unwrap_or(0),
            environment_id: launch.and_then(|l| l.environment_id.clone()),
            thread_id: launch.and_then(|l| l.thread_id.clone()),
            thread_url,
            last_error: launch.and_then(|l| l.error.clone()),
            is_relaunch,
        }
    }

    pub async fn launch_issue(&self, opts: LaunchIssueOptions) -> Result<CodeLaunchOutcome> {
        let repo_cfg = self
            .config
            .repos
            .iter()
            .find(|r| r.repo.trim().eq_ignore_ascii_case(opts.repo.trim()))
            .ok_or_else(|| {
                ZhermexError::NotFound(format!(
                    "repository '{}' is not configured in code.repos",
                    opts.repo
                ))
            })?;
        let snapshot = self.tracker.scan_repo(&repo_cfg.repo).await?;
        let tracked = snapshot
            .issues
            .iter()
            .find(|i| i.number == opts.issue_number)
            .ok_or_else(|| {
                ZhermexError::NotFound(format!(
                    "issue {}#{} not found among open issues",
                    repo_cfg.repo, opts.issue_number
                ))
            })?;
        if tracked.author_is_bot {
            return Err(ZhermexError::Conflict(format!(
                "Issue {}#{} is opened by a bot",
                repo_cfg.repo, opts.issue_number
            )));
        }
        if !tracked.blocked_by_open.is_empty() {
            let blocked = tracked
                .blocked_by_open
                .iter()
                .map(|n| format!("#{n}"))
                .collect::<Vec<_>>()
                .join(", ");
            return Err(ZhermexError::Conflict(format!(
                "Issue {}#{} is blocked by {blocked}",
                repo_cfg.repo, opts.issue_number
            )));
        }

        let previous_launch = self
            .store
            .get_code_issue_launch(&repo_cfg.repo, opts.issue_number)?;
        let now = Utc::now();
        let mut evaluated =
            self.evaluate_issue(repo_cfg, &snapshot, tracked, previous_launch.as_ref(), now);
        if let Some(pr_number) = evaluated.open_pr_number
            && !opts.force
        {
            return Err(ZhermexError::Conflict(format!(
                "Issue {}#{} already has an open PR (#{}); pass force=true to launch anyway",
                repo_cfg.repo, opts.issue_number, pr_number
            )));
        }
        match opts.tier {
            TierPreference::Auto => {}
            TierPreference::Low => {
                evaluated.tier = CodeTier::Low;
                evaluated.model = self.config.models.low.clone();
            }
            TierPreference::High => {
                evaluated.tier = CodeTier::High;
                evaluated.model = self.config.models.high.clone();
            }
        }
        self.launch_evaluated_issue(&evaluated, previous_launch.as_ref(), opts.dry_run, now)
            .await
    }

    pub async fn cleanup_branches(&self, opts: CleanupOptions) -> Result<CleanupReport> {
        let effective = if opts.force_dry_run {
            match self.config.cleanup.mode {
                CodeCleanupMode::Off => CodeCleanupMode::Off,
                _ => CodeCleanupMode::DryRun,
            }
        } else {
            self.config.cleanup.mode
        };
        if matches!(effective, CodeCleanupMode::Off) {
            return Ok(CleanupReport {
                mode: "off".to_string(),
                dry_run: false,
                deleted_count: 0,
                would_delete_count: 0,
                error_count: 0,
                entries: Vec::new(),
            });
        }
        let dry_run = matches!(effective, CodeCleanupMode::DryRun);
        let now = Utc::now();
        let orphan_days = self.config.cleanup.orphan_after_days;
        let mut entries = Vec::new();
        let mut deleted_count = 0usize;
        let mut would_delete_count = 0usize;
        let mut error_count = 0usize;

        for repo_cfg in &self.config.repos {
            if !matches_repo_filter(repo_cfg, opts.repo_filter.as_deref()) {
                continue;
            }
            let repo = repo_cfg.repo.clone();
            let default_branch = match self.tracker.scan_repo(&repo).await {
                Ok(snapshot) => snapshot.default_branch,
                Err(err) => {
                    let msg = err.to_string();
                    tracing::warn!(
                        repo = %repo,
                        error = %msg,
                        "code cleanup failed to scan repository; skipping cleanup"
                    );
                    error_count += 1;
                    entries.push(BranchCleanupEntry {
                        repo: repo.clone(),
                        branch: "*".to_string(),
                        reason: "Repository scan failed".to_string(),
                        action: BranchCleanupAction::Error,
                        error: Some(msg),
                    });
                    continue;
                }
            };
            let branches = match self.tracker.list_branches(&repo).await {
                Ok(branches) => branches,
                Err(err) => {
                    tracing::warn!(repo = %repo, error = %err, "code cleanup failed to list branches");
                    continue;
                }
            };
            let prs = match self.tracker.list_pull_requests(&repo).await {
                Ok(prs) => prs,
                Err(err) => {
                    tracing::warn!(repo = %repo, error = %err, "code cleanup failed to list pull requests");
                    continue;
                }
            };
            for branch in branches {
                if branch.protected
                    || branch.name == default_branch
                    || branch.name == "main"
                    || branch.name == "master"
                {
                    continue;
                }
                let Some(reason) = cleanup_reason(&branch.name, &branch, &prs, now, orphan_days)
                else {
                    continue;
                };
                let mut entry = BranchCleanupEntry {
                    repo: repo.clone(),
                    branch: branch.name.clone(),
                    reason,
                    action: BranchCleanupAction::WouldDelete,
                    error: None,
                };
                if dry_run {
                    would_delete_count += 1;
                } else {
                    match self.tracker.delete_branch(&repo, &branch.name).await {
                        Ok(()) => {
                            entry.action = BranchCleanupAction::Deleted;
                            deleted_count += 1;
                        }
                        Err(err) => {
                            let msg = err.to_string();
                            tracing::warn!(
                                repo = %repo,
                                branch = %branch.name,
                                error = %msg,
                                "code cleanup failed to delete branch"
                            );
                            entry.action = BranchCleanupAction::Error;
                            entry.error = Some(msg);
                            error_count += 1;
                        }
                    }
                }
                entries.push(entry);
            }
        }

        Ok(CleanupReport {
            mode: effective.as_str().to_string(),
            dry_run,
            deleted_count,
            would_delete_count,
            error_count,
            entries,
        })
    }

    pub async fn run_cycle(&self, opts: RunCycleOptions) -> Result<CodeCycleReport> {
        let now = Utc::now();
        let filter = opts.repo_filter.as_deref();
        let scanned_repos = self
            .config
            .repos
            .iter()
            .filter(|r| matches_repo_filter(r, filter))
            .count();
        let (issues, repo_errors) = self.scan_repos(filter).await?;
        let pool: Vec<EvaluatedIssue> = issues
            .into_iter()
            .filter(|issue| self.is_auto_candidate(issue, now))
            .collect();
        let max = opts.max_per_run.unwrap_or(self.config.max_per_run);
        let selected = self.round_robin_select(&pool, max);
        let selected_keys: HashSet<(String, u64)> = selected
            .iter()
            .map(|issue| (issue.repo.clone(), issue.number))
            .collect();
        let remaining_eligible: Vec<EvaluatedIssue> = pool
            .iter()
            .filter(|issue| !selected_keys.contains(&(issue.repo.clone(), issue.number)))
            .cloned()
            .collect();

        let mut launched = Vec::new();
        for issue in &selected {
            let mut effective = issue.clone();
            if let Some(forced_tier) = match opts.tier_override {
                TierPreference::Auto => None,
                TierPreference::Low => Some(CodeTier::Low),
                TierPreference::High => Some(CodeTier::High),
            } {
                effective.tier = forced_tier;
                effective.model = match forced_tier {
                    CodeTier::High => self.config.models.high.clone(),
                    CodeTier::Low => self.config.models.low.clone(),
                };
            }
            let previous_launch = self
                .store
                .get_code_issue_launch(&effective.repo, effective.number)?;
            let outcome = self
                .launch_evaluated_issue(&effective, previous_launch.as_ref(), opts.dry_run, now)
                .await?;
            launched.push(outcome);
        }

        let cleanup = if opts.no_cleanup {
            None
        } else {
            match self
                .cleanup_branches(CleanupOptions {
                    force_dry_run: opts.dry_run,
                    repo_filter: opts.repo_filter.clone(),
                })
                .await
            {
                Ok(report) => Some(report),
                Err(err) => {
                    tracing::warn!(error = %err, "code cleanup failed");
                    None
                }
            }
        };

        let mut report = CodeCycleReport {
            dry_run: opts.dry_run,
            scanned_repos,
            launched,
            remaining_eligible,
            repo_errors,
            cleanup,
            markdown: String::new(),
        };
        report.markdown = Self::render_cycle_markdown(&report, now);
        Ok(report)
    }

    pub fn render_cycle_markdown(report: &CodeCycleReport, now: DateTime<Utc>) -> String {
        let cleanup_visible = report.cleanup.as_ref().is_some_and(|cleanup| {
            !cleanup.dry_run && (cleanup.deleted_count > 0 || cleanup.error_count > 0)
        });
        if report.launched.is_empty() && report.repo_errors.is_empty() && !cleanup_visible {
            return String::new();
        }

        let mut sections: Vec<String> = Vec::new();
        let mut header = format!("# Code — {}", now.format("%d/%m/%Y"));
        if report.dry_run {
            header.push_str(" (dry-run)");
        }
        sections.push(header);

        if !report.launched.is_empty() {
            let mut lines = Vec::new();
            for item in &report.launched {
                let mut line = format!(
                    "- [{}#{}]({}) — {}",
                    item.repo, item.issue_number, item.issue_url, item.issue_title
                );
                let mut parts: Vec<String> = Vec::new();
                if let Some(thread_url) = item.thread_url.as_deref().filter(|s| !s.is_empty()) {
                    let label = item
                        .thread_id
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("thread");
                    parts.push(format!("[{label}]({thread_url})"));
                } else if let Some(thread_id) = item.thread_id.as_deref().filter(|s| !s.is_empty())
                {
                    parts.push(format!("`{thread_id}`"));
                }
                parts.push(format!("`{}`", item.tier.as_str()));
                parts.push(format!("{} msg", item.human_comments_count));
                if item.is_relaunch {
                    parts.push("🔁 relance".to_string());
                }
                if item.status == "failed" {
                    let err = item.error.as_deref().unwrap_or("launch failed");
                    parts.push(format!("❌ {err}"));
                } else if item.dry_run {
                    parts.push("dry-run".to_string());
                }
                for part in parts {
                    line.push_str(" · ");
                    line.push_str(&part);
                }
                lines.push(line);
            }
            sections.push(lines.join("\n"));
        }

        if !report.remaining_eligible.is_empty() {
            let mut lines = vec![
                "## Reste en file".to_string(),
                String::new(),
                "| Issue | Projet | Tier | Statut |".to_string(),
                "| --- | --- | --- | --- |".to_string(),
            ];
            for issue in &report.remaining_eligible {
                lines.push(format!(
                    "| [{}#{}]({}) | {} | {} | {} |",
                    issue.repo,
                    issue.number,
                    issue.url,
                    issue.t3_project,
                    issue.tier.as_str(),
                    issue.status.as_str()
                ));
            }
            sections.push(lines.join("\n"));
        }

        if let Some(cleanup) = &report.cleanup
            && !cleanup.dry_run
            && (cleanup.deleted_count > 0 || cleanup.error_count > 0)
        {
            let mut lines = vec!["## Nettoyage branches".to_string(), String::new()];
            for entry in cleanup
                .entries
                .iter()
                .filter(|e| e.action == BranchCleanupAction::Deleted)
            {
                lines.push(format!(
                    "- {}: `{}` — {}",
                    entry.repo, entry.branch, entry.reason
                ));
            }
            for entry in cleanup
                .entries
                .iter()
                .filter(|e| e.action == BranchCleanupAction::Error)
            {
                let err = entry.error.as_deref().unwrap_or("error");
                lines.push(format!(
                    "- {}: `{}` — {} (erreur: {err})",
                    entry.repo, entry.branch, entry.reason
                ));
            }
            sections.push(lines.join("\n"));
        }

        if !report.repo_errors.is_empty() {
            let mut lines = vec!["## Erreurs scan".to_string(), String::new()];
            for err in &report.repo_errors {
                lines.push(format!("- {err}"));
            }
            sections.push(lines.join("\n"));
        }

        sections.join("\n\n")
    }

    fn is_auto_candidate(&self, issue: &EvaluatedIssue, now: DateTime<Utc>) -> bool {
        match issue.status {
            CodeIssueStatus::Eligible | CodeIssueStatus::RelaunchDue => true,
            CodeIssueStatus::Failed => match parse_ts(issue.launched_at.as_deref()) {
                Some(at) => {
                    let newer_comment = parse_ts(issue.last_human_comment_at.as_deref())
                        .is_some_and(|commented_at| commented_at > at);
                    let cooldown_expired = now.signed_duration_since(at)
                        >= Duration::days(self.config.retry_after_days as i64);
                    newer_comment || cooldown_expired
                }
                None => true,
            },
            _ => false,
        }
    }

    fn round_robin_select(&self, pool: &[EvaluatedIssue], max: usize) -> Vec<EvaluatedIssue> {
        let mut order: Vec<String> = Vec::new();
        for repo in &self.config.repos {
            if !order
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&repo.repo))
            {
                order.push(repo.repo.clone());
            }
        }
        for issue in pool {
            if !order
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&issue.repo))
            {
                order.push(issue.repo.clone());
            }
        }
        let mut buckets: Vec<Vec<EvaluatedIssue>> = Vec::new();
        for repo in &order {
            let items: Vec<EvaluatedIssue> = pool
                .iter()
                .filter(|issue| issue.repo.eq_ignore_ascii_case(repo))
                .cloned()
                .collect();
            if !items.is_empty() {
                buckets.push(items);
            }
        }
        let mut out = Vec::new();
        let mut round = 0usize;
        loop {
            let mut progressed = false;
            for bucket in &buckets {
                if let Some(item) = bucket.get(round) {
                    if out.len() >= max {
                        return out;
                    }
                    out.push(item.clone());
                    progressed = true;
                }
            }
            if !progressed || out.len() >= max {
                break;
            }
            round += 1;
        }
        out
    }

    async fn launch_evaluated_issue(
        &self,
        issue: &EvaluatedIssue,
        previous_launch: Option<&CodeIssueLaunchRecord>,
        dry_run: bool,
        now: DateTime<Utc>,
    ) -> Result<CodeLaunchOutcome> {
        let request = WorkerLaunchRequest {
            project: issue.t3_project.clone(),
            title: format!("{}#{} — {}", issue.repo, issue.number, issue.title),
            prompt: build_issue_prompt(issue, previous_launch),
            model: issue.model.clone(),
            base_ref: issue.base_ref.clone(),
        };
        let mut outcome = CodeLaunchOutcome {
            repo: issue.repo.clone(),
            issue_number: issue.number,
            issue_title: issue.title.clone(),
            issue_url: issue.url.clone(),
            t3_project: issue.t3_project.clone(),
            tier: issue.tier,
            model: issue.model.clone(),
            dry_run,
            is_relaunch: issue.is_relaunch,
            human_comments_count: issue.human_comments_count,
            status: String::new(),
            environment_id: None,
            thread_id: None,
            thread_url: None,
            error: None,
        };
        if dry_run {
            outcome.status = "dry_run".to_string();
            return Ok(outcome);
        }

        match self.worker.launch_issue(&request).await {
            Ok(result) => {
                let thread_url = result.session_url.clone().or_else(|| {
                    self.worker
                        .build_session_url(&result.environment_id, &result.thread_id)
                });
                self.store.record_code_issue_launch(UpsertCodeLaunchInput {
                    repo: issue.repo.clone(),
                    issue_number: issue.number,
                    issue_title: issue.title.clone(),
                    issue_url: issue.url.clone(),
                    status: "launched".to_string(),
                    tier: issue.tier.as_str().to_string(),
                    model: issue.model.clone(),
                    t3_project: issue.t3_project.clone(),
                    environment_id: Some(result.environment_id.clone()),
                    thread_id: Some(result.thread_id.clone()),
                    error: None,
                    launched_at: Some(format_ts(now)),
                    last_human_comment_at: issue.last_human_comment_at.clone(),
                })?;
                outcome.status = "launched".to_string();
                outcome.environment_id = Some(result.environment_id);
                outcome.thread_id = Some(result.thread_id);
                outcome.thread_url = thread_url;
                Ok(outcome)
            }
            Err(err) => {
                let error = err.to_string();
                tracing::warn!(
                    repo = %issue.repo,
                    issue = issue.number,
                    error = %error,
                    "code issue launch failed"
                );
                self.store.record_code_issue_launch(UpsertCodeLaunchInput {
                    repo: issue.repo.clone(),
                    issue_number: issue.number,
                    issue_title: issue.title.clone(),
                    issue_url: issue.url.clone(),
                    status: "failed".to_string(),
                    tier: issue.tier.as_str().to_string(),
                    model: issue.model.clone(),
                    t3_project: issue.t3_project.clone(),
                    environment_id: None,
                    thread_id: None,
                    error: Some(error.clone()),
                    launched_at: Some(format_ts(now)),
                    last_human_comment_at: issue.last_human_comment_at.clone(),
                })?;
                outcome.status = "failed".to_string();
                outcome.error = Some(error);
                Ok(outcome)
            }
        }
    }
}

fn matches_repo_filter(repo_cfg: &CodeRepoConfig, filter: Option<&str>) -> bool {
    let Some(filter) = filter.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    repo_cfg.repo.trim().eq_ignore_ascii_case(filter)
        || repo_cfg
            .repo
            .split('/')
            .nth(1)
            .is_some_and(|name| name.eq_ignore_ascii_case(filter))
}

fn resolve_tier(config: &ProfileCodeConfig, labels: &[String]) -> CodeTier {
    let low = config.tier_low_label.trim();
    let high = config.tier_high_label.trim();
    let has_label = |wanted: &str| {
        !wanted.is_empty()
            && labels
                .iter()
                .any(|label| label.trim().eq_ignore_ascii_case(wanted))
    };
    if has_label(low) {
        CodeTier::Low
    } else if has_label(high) {
        CodeTier::High
    } else {
        CodeTier::Low
    }
}

fn matched_skip_label(config: &ProfileCodeConfig, labels: &[String]) -> Option<String> {
    for label in labels {
        let trimmed = label.trim();
        if trimmed.is_empty() {
            continue;
        }
        if config
            .skip_labels
            .iter()
            .any(|skip| skip.trim().eq_ignore_ascii_case(trimmed))
        {
            return Some(label.clone());
        }
    }
    None
}

fn find_open_pr<'a>(
    issue: &'a TrackedIssue,
    snapshot: &'a TrackedRepoSnapshot,
) -> Option<&'a TrackedOpenPr> {
    if let Some(pr) = issue.linked_open_prs.first() {
        return Some(pr);
    }
    let branch_re = Regex::new(&format!(r"(?i)(?:^|/|-)issue-{}(?:[^0-9]|$)", issue.number)).ok();
    for pr in &snapshot.open_prs {
        if pr.closing_issue_numbers.contains(&issue.number) {
            return Some(pr);
        }
        let text = format!("{}\n{}", pr.title, pr.body);
        let closes_issue = CLOSING_REF_RE.captures_iter(&text).any(|caps| {
            caps.get(1).and_then(|m| m.as_str().parse::<u64>().ok()) == Some(issue.number)
        });
        if closes_issue {
            return Some(pr);
        }
        let head = pr.head_ref.trim();
        if head
            .to_ascii_lowercase()
            .starts_with(&format!("t3/issue-{}-", issue.number))
        {
            return Some(pr);
        }
        if let Some(re) = &branch_re
            && re.is_match(head)
        {
            return Some(pr);
        }
    }
    None
}

fn parse_ts(raw: Option<&str>) -> Option<DateTime<Utc>> {
    raw.and_then(|s| DateTime::parse_from_rfc3339(s.trim()).ok())
        .map(|dt| dt.with_timezone(&Utc))
}

fn format_ts(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn parse_screenshot_pr_number(name: &str) -> Option<u64> {
    let rest = name.strip_prefix("screenshots/pr-")?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse::<u64>().ok()
}

fn cleanup_reason(
    name: &str,
    branch: &TrackedBranch,
    prs: &[TrackedPullRequestSummary],
    now: DateTime<Utc>,
    orphan_days: u32,
) -> Option<String> {
    if let Some(rest) = name.strip_prefix("t3/") {
        if rest.trim().is_empty() {
            return None;
        }
        let matching: Vec<&TrackedPullRequestSummary> =
            prs.iter().filter(|pr| pr.head_ref == name).collect();
        if matching.iter().any(|pr| pr.state == TrackedPrState::Open) {
            return None;
        }
        if let Some(merged) = matching
            .iter()
            .filter(|pr| pr.state == TrackedPrState::Merged)
            .max_by_key(|pr| pr.number)
        {
            return Some(format!("PR #{} merged", merged.number));
        }
        let latest_pr_update = matching.iter().filter_map(|pr| pr.updated_at).max();
        let latest = match (latest_pr_update, branch.committed_at) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }?;
        let age = now.signed_duration_since(latest);
        if age >= Duration::days(orphan_days as i64) {
            return Some(format!("Orphan/closed > {orphan_days}d"));
        }
        return None;
    }
    if let Some(pr_number) = parse_screenshot_pr_number(name) {
        match prs.iter().find(|pr| pr.number == pr_number) {
            Some(pr) if matches!(pr.state, TrackedPrState::Merged | TrackedPrState::Closed) => {
                return Some(format!("PR #{pr_number} merged/closed"));
            }
            _ => return None,
        }
    }
    None
}

/// Returns true for Renovate's noisy pinned "Dependency Dashboard" tracking issue,
/// which should be completely excluded from scans and UI listings.
pub fn is_renovate_dependency_dashboard(issue: &TrackedIssue) -> bool {
    let title = issue.title.trim().to_ascii_lowercase();
    if !title.contains("dependency dashboard") {
        return false;
    }
    let author = issue.author.trim().to_ascii_lowercase();
    let by_renovate = author == "renovate"
        || author == "renovate[bot]"
        || author == "app/renovate"
        || issue.author_is_bot;
    let has_renovate_label = issue
        .labels
        .iter()
        .any(|l| l.eq_ignore_ascii_case("renovate") || l.eq_ignore_ascii_case("dependencies"));
    by_renovate || has_renovate_label
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use async_trait::async_trait;
    use tempfile::tempdir;
    use zhermex_core::code::{
        TrackedComment, TrackerConnectionStatus, WorkerConnectionStatus, WorkerLaunchResult,
    };
    use zhermex_core::config::{CodeCleanupConfig, CodeModelsConfig};

    struct MockTracker {
        snapshots: HashMap<String, std::result::Result<TrackedRepoSnapshot, String>>,
        branches: HashMap<String, Vec<TrackedBranch>>,
        prs: HashMap<String, Vec<TrackedPullRequestSummary>>,
        deleted: Mutex<Vec<(String, String)>>,
    }

    impl MockTracker {
        fn new() -> Self {
            Self {
                snapshots: HashMap::new(),
                branches: HashMap::new(),
                prs: HashMap::new(),
                deleted: Mutex::new(Vec::new()),
            }
        }

        fn with_snapshot(mut self, snapshot: TrackedRepoSnapshot) -> Self {
            self.snapshots.insert(snapshot.repo.clone(), Ok(snapshot));
            self
        }

        fn with_error(mut self, repo: &str) -> Self {
            self.snapshots
                .insert(repo.to_string(), Err("boom".to_string()));
            self
        }

        fn with_branches(mut self, repo: &str, branches: Vec<TrackedBranch>) -> Self {
            self.branches.insert(repo.to_string(), branches);
            self
        }

        fn with_prs(mut self, repo: &str, prs: Vec<TrackedPullRequestSummary>) -> Self {
            self.prs.insert(repo.to_string(), prs);
            self
        }
    }

    #[async_trait]
    impl CodeTracker for MockTracker {
        fn kind(&self) -> &'static str {
            "mock"
        }

        async fn test_connection(&self) -> Result<TrackerConnectionStatus> {
            Ok(TrackerConnectionStatus {
                ok: true,
                kind: "mock".to_string(),
                identity: Some("mock".to_string()),
                detail: None,
                error: None,
            })
        }

        async fn scan_repo(&self, repo: &str) -> Result<TrackedRepoSnapshot> {
            match self.snapshots.get(repo) {
                Some(Ok(snapshot)) => Ok(snapshot.clone()),
                Some(Err(err)) => Err(ZhermexError::Tool(err.clone())),
                None => Err(ZhermexError::NotFound(format!("no snapshot for {repo}"))),
            }
        }

        async fn list_branches(&self, repo: &str) -> Result<Vec<TrackedBranch>> {
            Ok(self.branches.get(repo).cloned().unwrap_or_default())
        }

        async fn list_pull_requests(&self, repo: &str) -> Result<Vec<TrackedPullRequestSummary>> {
            Ok(self.prs.get(repo).cloned().unwrap_or_default())
        }

        async fn delete_branch(&self, repo: &str, branch: &str) -> Result<()> {
            self.deleted
                .lock()
                .unwrap()
                .push((repo.to_string(), branch.to_string()));
            Ok(())
        }
    }

    struct MockWorker {
        calls: Mutex<Vec<WorkerLaunchRequest>>,
        fail_title_contains: Mutex<HashSet<String>>,
    }

    impl MockWorker {
        fn new() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                fail_title_contains: Mutex::new(HashSet::new()),
            }
        }

        fn fail_on(self, needle: &str) -> Self {
            self.fail_title_contains
                .lock()
                .unwrap()
                .insert(needle.to_string());
            self
        }

        fn call_count(&self) -> usize {
            self.calls.lock().unwrap().len()
        }
    }

    #[async_trait]
    impl CodeWorker for MockWorker {
        fn kind(&self) -> &'static str {
            "mock_worker"
        }

        async fn test_connection(&self) -> Result<WorkerConnectionStatus> {
            Ok(WorkerConnectionStatus {
                ok: true,
                kind: "mock_worker".to_string(),
                identity: None,
                detail: None,
                error: None,
            })
        }

        async fn launch_issue(&self, req: &WorkerLaunchRequest) -> Result<WorkerLaunchResult> {
            self.calls.lock().unwrap().push(req.clone());
            let should_fail = self
                .fail_title_contains
                .lock()
                .unwrap()
                .iter()
                .any(|needle| req.title.contains(needle));
            if should_fail {
                return Err(ZhermexError::Tool("worker unavailable".to_string()));
            }
            let n = self.calls.lock().unwrap().len();
            Ok(WorkerLaunchResult {
                environment_id: "env-1".to_string(),
                thread_id: format!("thr-{n}"),
                session_url: Some(format!("https://app.t3.codes/threads/env-1/thr-{n}")),
            })
        }

        fn build_session_url(&self, environment_id: &str, thread_id: &str) -> Option<String> {
            Some(format!(
                "https://app.t3.codes/threads/{environment_id}/{thread_id}"
            ))
        }
    }

    fn code_config(repos: &[(&str, &str)]) -> ProfileCodeConfig {
        ProfileCodeConfig {
            repos: repos
                .iter()
                .map(|(repo, project)| CodeRepoConfig {
                    repo: repo.to_string(),
                    t3_project: project.to_string(),
                    base_ref: None,
                })
                .collect(),
            max_per_run: 2,
            retry_after_days: 7,
            skip_labels: vec!["wontfix".to_string(), "draft".to_string()],
            tier_high_label: "tier:high".to_string(),
            tier_low_label: "tier:low".to_string(),
            models: CodeModelsConfig {
                high: "antigravity:gemini-4-neon".to_string(),
                low: "opencode:deepseek".to_string(),
            },
            cleanup: CodeCleanupConfig {
                mode: CodeCleanupMode::DryRun,
                orphan_after_days: 7,
            },
        }
    }

    fn issue(number: u64, title: &str) -> TrackedIssue {
        TrackedIssue {
            number,
            title: title.to_string(),
            url: format!("https://github.com/acme/app/issues/{number}"),
            author: "alice".to_string(),
            author_is_bot: false,
            labels: Vec::new(),
            blocked_by_open: Vec::new(),
            linked_open_prs: Vec::new(),
            human_comments_count: 0,
            last_human_comment: None,
        }
    }

    fn snapshot(repo: &str, issues: Vec<TrackedIssue>) -> TrackedRepoSnapshot {
        TrackedRepoSnapshot {
            repo: repo.to_string(),
            default_branch: "main".to_string(),
            issues,
            open_prs: Vec::new(),
        }
    }

    fn launch_record(
        repo: &str,
        number: u64,
        status: &str,
        launched_at: &str,
        last_comment_at: Option<&str>,
    ) -> CodeIssueLaunchRecord {
        CodeIssueLaunchRecord {
            id: "launch-1".to_string(),
            repo: repo.to_string(),
            issue_number: number,
            issue_title: "Issue".to_string(),
            issue_url: format!("https://github.com/{repo}/issues/{number}"),
            status: status.to_string(),
            tier: "low".to_string(),
            model: "opencode:deepseek".to_string(),
            t3_project: "app".to_string(),
            environment_id: Some("env-1".to_string()),
            thread_id: Some("thr-old".to_string()),
            error: if status == "failed" {
                Some("previous failure".to_string())
            } else {
                None
            },
            launched_at: launched_at.to_string(),
            last_human_comment_at: last_comment_at.map(ToString::to_string),
            launch_count: 1,
            updated_at: launched_at.to_string(),
        }
    }

    fn open_pr(number: u64, head_ref: &str, body: &str) -> TrackedOpenPr {
        TrackedOpenPr {
            number,
            title: format!("PR {number}"),
            url: format!("https://github.com/acme/app/pull/{number}"),
            head_ref: head_ref.to_string(),
            body: body.to_string(),
            closing_issue_numbers: Vec::new(),
        }
    }

    fn engine_with(
        store: ProfileStore,
        tracker: Arc<dyn CodeTracker>,
        worker: Arc<dyn CodeWorker>,
        config: ProfileCodeConfig,
    ) -> CodeEngine {
        CodeEngine::new(tracker, worker, store, config)
    }

    #[test]
    fn resolves_tier_priority_base_ref_and_defaults() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let worker: Arc<dyn CodeWorker> = Arc::new(MockWorker::new());
        let tracker: Arc<dyn CodeTracker> = Arc::new(MockTracker::new());
        let mut cfg = code_config(&[("acme/app", "app")]);
        cfg.repos[0].base_ref = Some("origin/dev".to_string());
        let engine = engine_with(store, tracker, worker, cfg.clone());
        let now = Utc::now();
        let repo_cfg = &cfg.repos[0];
        let mut snap = snapshot("acme/app", Vec::new());

        let mut high = issue(1, "high");
        high.labels = vec!["TIER:HIGH".to_string()];
        let evaluated = engine.evaluate_issue(repo_cfg, &snap, &high, None, now);
        assert_eq!(evaluated.tier, CodeTier::High);
        assert_eq!(evaluated.model, "antigravity:gemini-4-neon");
        assert_eq!(evaluated.base_ref, "origin/dev");

        let mut both = issue(2, "both");
        both.labels = vec!["tier:low".to_string(), "tier:high".to_string()];
        let evaluated = engine.evaluate_issue(repo_cfg, &snap, &both, None, now);
        assert_eq!(evaluated.tier, CodeTier::Low);

        let default_issue = issue(3, "default");
        let evaluated = engine.evaluate_issue(repo_cfg, &snap, &default_issue, None, now);
        assert_eq!(evaluated.tier, CodeTier::Low);
        assert_eq!(evaluated.model, "opencode:deepseek");

        cfg.repos[0].base_ref = None;
        let engine = engine_with(
            ProfileStore::open(&dir.path().join("state2.db")).unwrap(),
            Arc::new(MockTracker::new()),
            Arc::new(MockWorker::new()),
            cfg.clone(),
        );
        snap.default_branch = "trunk".to_string();
        let evaluated = engine.evaluate_issue(&cfg.repos[0], &snap, &default_issue, None, now);
        assert_eq!(evaluated.base_ref, "origin/trunk");
    }

    #[test]
    fn associates_open_prs_via_links_closing_refs_and_branches() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let worker: Arc<dyn CodeWorker> = Arc::new(MockWorker::new());
        let tracker: Arc<dyn CodeTracker> = Arc::new(MockTracker::new());
        let cfg = code_config(&[("acme/app", "app")]);
        let engine = engine_with(store, tracker, worker, cfg.clone());
        let now = Utc::now();

        let mut linked = issue(10, "linked");
        let mut pr = open_pr(20, "feature/other", "");
        pr.closing_issue_numbers = vec![10];
        linked.linked_open_prs = vec![pr];

        let mut closing = issue(11, "closing");
        let mut pr_closing = open_pr(21, "feature/y", "Some text\nFixes #11\n");
        pr_closing.closing_issue_numbers = vec![11];
        closing.linked_open_prs = Vec::new();

        let issue_branch = issue(12, "branch");
        let issue_ref = issue(13, "body-ref");
        let pr_issue_branch = open_pr(22, "t3/issue-12-add-thing", "");
        let pr_body_ref = open_pr(23, "feature/z", "Resolves #13");

        let mut snap = snapshot(
            "acme/app",
            vec![
                linked.clone(),
                closing.clone(),
                issue_branch.clone(),
                issue_ref.clone(),
                issue(14, "free"),
            ],
        );
        snap.open_prs = vec![
            open_pr(30, "random", "Closes #10"),
            pr_closing,
            pr_issue_branch,
            pr_body_ref,
        ];
        let repo_cfg = &cfg.repos[0];

        let evaluated = engine.evaluate_issue(repo_cfg, &snap, &linked, None, now);
        assert_eq!(evaluated.status, CodeIssueStatus::PrOpen);
        assert_eq!(evaluated.open_pr_number, Some(20));

        let evaluated = engine.evaluate_issue(repo_cfg, &snap, &closing, None, now);
        assert_eq!(evaluated.status, CodeIssueStatus::PrOpen);
        assert_eq!(evaluated.open_pr_number, Some(21));

        let evaluated = engine.evaluate_issue(repo_cfg, &snap, &issue_branch, None, now);
        assert_eq!(evaluated.status, CodeIssueStatus::PrOpen);
        assert_eq!(evaluated.open_pr_number, Some(22));

        let evaluated = engine.evaluate_issue(repo_cfg, &snap, &issue_ref, None, now);
        assert_eq!(evaluated.status, CodeIssueStatus::PrOpen);
        assert_eq!(evaluated.open_pr_number, Some(23));

        let free = issue(14, "free");
        let evaluated = engine.evaluate_issue(repo_cfg, &snap, &free, None, now);
        assert_eq!(evaluated.status, CodeIssueStatus::Eligible);
        assert_eq!(evaluated.open_pr_number, None);
    }

    #[test]
    fn skips_bots_and_labels_and_blocks_blocked_issues() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let cfg = code_config(&[("acme/app", "app")]);
        let engine = engine_with(
            store,
            Arc::new(MockTracker::new()),
            Arc::new(MockWorker::new()),
            cfg.clone(),
        );
        let now = Utc::now();
        let repo_cfg = &cfg.repos[0];
        let snap = snapshot("acme/app", Vec::new());

        let mut bot = issue(1, "bot");
        bot.author_is_bot = true;
        bot.labels = vec!["wontfix".to_string()];
        bot.blocked_by_open = vec![9];
        let evaluated = engine.evaluate_issue(repo_cfg, &snap, &bot, None, now);
        assert_eq!(evaluated.status, CodeIssueStatus::Skipped);
        assert_eq!(evaluated.status_reason.as_deref(), Some("Opened by bot"));

        let mut labeled = issue(2, "labeled");
        labeled.labels = vec!["WONTFIX".to_string()];
        let evaluated = engine.evaluate_issue(repo_cfg, &snap, &labeled, None, now);
        assert_eq!(evaluated.status, CodeIssueStatus::Skipped);
        assert!(
            evaluated
                .status_reason
                .as_deref()
                .unwrap_or_default()
                .contains("Label:")
        );

        let mut blocked = issue(3, "blocked");
        blocked.blocked_by_open = vec![42, 43];
        let evaluated = engine.evaluate_issue(repo_cfg, &snap, &blocked, None, now);
        assert_eq!(evaluated.status, CodeIssueStatus::Blocked);
        assert!(
            evaluated
                .status_reason
                .as_deref()
                .unwrap_or_default()
                .contains("#42")
        );
        assert_eq!(evaluated.blocked_by, vec![42, 43]);
    }

    #[test]
    fn applies_cooldown_and_relaunches_on_new_human_comments() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let cfg = code_config(&[("acme/app", "app")]);
        let engine = engine_with(
            store,
            Arc::new(MockTracker::new()),
            Arc::new(MockWorker::new()),
            cfg.clone(),
        );
        let now = DateTime::parse_from_rfc3339("2026-12-23T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let repo_cfg = &cfg.repos[0];
        let snap = snapshot("acme/app", Vec::new());

        let launched_recent =
            launch_record("acme/app", 1, "launched", "2026-12-21T12:00:00Z", None);
        let evaluated =
            engine.evaluate_issue(repo_cfg, &snap, &issue(1, "x"), Some(&launched_recent), now);
        assert_eq!(evaluated.status, CodeIssueStatus::Launched);
        assert!(!evaluated.is_relaunch);
        assert_eq!(
            evaluated.thread_url.as_deref(),
            Some("https://app.t3.codes/threads/env-1/thr-old")
        );
        assert_eq!(evaluated.launch_count, 1);

        let mut commented = issue(2, "y");
        commented.human_comments_count = 2;
        commented.last_human_comment = Some(TrackedComment {
            author: "bob".to_string(),
            is_bot: false,
            created_at: DateTime::parse_from_rfc3339("2026-12-22T10:00:00Z")
                .unwrap()
                .with_timezone(&Utc),
        });
        let launched_old = launch_record("acme/app", 2, "launched", "2026-12-21T12:00:00Z", None);
        let evaluated =
            engine.evaluate_issue(repo_cfg, &snap, &commented, Some(&launched_old), now);
        assert_eq!(evaluated.status, CodeIssueStatus::RelaunchDue);
        assert!(evaluated.is_relaunch);
        assert_eq!(evaluated.last_human_comment_author.as_deref(), Some("bob"));
        assert_eq!(
            evaluated.last_human_comment_at.as_deref(),
            Some("2026-12-22T10:00:00Z")
        );

        let launched_expired =
            launch_record("acme/app", 3, "launched", "2026-12-10T12:00:00Z", None);
        let evaluated = engine.evaluate_issue(
            repo_cfg,
            &snap,
            &issue(3, "z"),
            Some(&launched_expired),
            now,
        );
        assert_eq!(evaluated.status, CodeIssueStatus::Eligible);

        let failed_recent = launch_record("acme/app", 4, "failed", "2026-12-22T12:00:00Z", None);
        let mut failed_issue = issue(4, "failed");
        failed_issue.last_human_comment = Some(TrackedComment {
            author: "bob".to_string(),
            is_bot: false,
            created_at: DateTime::parse_from_rfc3339("2026-12-22T18:00:00Z")
                .unwrap()
                .with_timezone(&Utc),
        });
        let evaluated =
            engine.evaluate_issue(repo_cfg, &snap, &failed_issue, Some(&failed_recent), now);
        assert_eq!(evaluated.status, CodeIssueStatus::Failed);
        assert!(evaluated.is_relaunch);
        assert_eq!(evaluated.last_error.as_deref(), Some("previous failure"));
    }

    #[tokio::test]
    async fn run_cycle_selects_round_robin_and_isolates_failures_and_repo_errors() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let tracker = Arc::new(
            MockTracker::new()
                .with_snapshot(snapshot(
                    "acme/r1",
                    vec![
                        issue(1, "Fail me"),
                        issue(2, "r1-second"),
                        issue(3, "r1-third"),
                    ],
                ))
                .with_error("acme/broken")
                .with_snapshot(snapshot("acme/r2", vec![issue(4, "r2-first")]))
                .with_snapshot(snapshot("acme/r3", vec![issue(5, "r3-first")])),
        );
        let worker = MockWorker::new().fail_on("Fail me");
        let mut cfg = code_config(&[
            ("acme/r1", "p1"),
            ("acme/broken", "pb"),
            ("acme/r2", "p2"),
            ("acme/r3", "p3"),
        ]);
        cfg.max_per_run = 3;
        cfg.cleanup.mode = CodeCleanupMode::Off;
        let engine = engine_with(store.clone(), tracker.clone(), Arc::new(worker), cfg);

        let report = engine
            .run_cycle(RunCycleOptions {
                no_cleanup: true,
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(report.scanned_repos, 4);
        assert_eq!(report.repo_errors.len(), 1);
        assert!(report.repo_errors[0].contains("acme/broken"));
        assert_eq!(report.launched.len(), 3);
        // Round-robin picks r1#1 (fails), r2#4, r3#5.
        let picked: Vec<(String, u64)> = report
            .launched
            .iter()
            .map(|o| (o.repo.clone(), o.issue_number))
            .collect();
        assert_eq!(
            picked,
            vec![
                ("acme/r1".to_string(), 1),
                ("acme/r2".to_string(), 4),
                ("acme/r3".to_string(), 5),
            ]
        );
        assert_eq!(report.launched[0].status, "failed");
        assert!(
            report.launched[0]
                .error
                .as_deref()
                .unwrap_or_default()
                .contains("worker unavailable")
        );
        assert_eq!(report.launched[1].status, "launched");
        assert_eq!(report.launched[2].status, "launched");
        // Remaining eligible issues are r1#2 and r1#3.
        let remaining: Vec<u64> = report.remaining_eligible.iter().map(|i| i.number).collect();
        assert_eq!(remaining, vec![2, 3]);

        let failed_rec = store
            .get_code_issue_launch("acme/r1", 1)
            .unwrap()
            .expect("failed record persisted");
        assert_eq!(failed_rec.status, "failed");
        assert_eq!(
            failed_rec.error.as_deref(),
            Some("tool error: worker unavailable")
        );
        let ok_rec = store
            .get_code_issue_launch("acme/r2", 4)
            .unwrap()
            .expect("launched record persisted");
        assert_eq!(ok_rec.status, "launched");
        assert_eq!(ok_rec.thread_id.as_deref(), Some("thr-2"));

        // Subsequent auto-run must not retry the recent failure and picks the remaining r1 issues.
        let calls_before = ok_rec.launch_count;
        assert_eq!(calls_before, 1);
        let report2 = engine
            .run_cycle(RunCycleOptions {
                max_per_run: Some(1),
                no_cleanup: true,
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(report2.launched.len(), 1);
        assert_eq!(report2.launched[0].issue_number, 2);
    }

    #[tokio::test]
    async fn dry_run_cycle_does_not_call_worker_or_persist() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let tracker = Arc::new(
            MockTracker::new().with_snapshot(snapshot("acme/app", vec![issue(1, "first")])),
        );
        let worker = Arc::new(MockWorker::new());
        let mut cfg = code_config(&[("acme/app", "app")]);
        cfg.cleanup.mode = CodeCleanupMode::Apply;
        let engine = engine_with(store.clone(), tracker, worker.clone(), cfg);

        let report = engine
            .run_cycle(RunCycleOptions {
                dry_run: true,
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(report.dry_run);
        assert_eq!(report.launched.len(), 1);
        assert_eq!(report.launched[0].status, "dry_run");
        assert_eq!(worker.call_count(), 0);
        assert!(store.list_code_issue_launches(None).unwrap().is_empty());
        let cleanup = report.cleanup.expect("cleanup report");
        assert!(cleanup.dry_run);
        assert_eq!(cleanup.mode, "dry_run");
    }

    #[tokio::test]
    async fn manual_launch_bypasses_skip_labels_and_cooldown_and_honors_conflict_force() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let mut skipped = issue(7, "wontfix feature");
        skipped.labels = vec!["wontfix".to_string()];
        let with_pr = issue(8, "has pr");
        let mut snap = snapshot("acme/app", vec![skipped.clone(), with_pr.clone()]);
        snap.open_prs = vec![open_pr(55, "feature/x", "Closes #8")];
        let tracker = Arc::new(MockTracker::new().with_snapshot(snap));
        let worker = Arc::new(MockWorker::new());
        let cfg = code_config(&[("acme/app", "app")]);
        let engine = engine_with(store.clone(), tracker, worker.clone(), cfg);

        let outcome = engine
            .launch_issue(LaunchIssueOptions {
                repo: "acme/app".to_string(),
                issue_number: 7,
                tier: TierPreference::High,
                dry_run: false,
                force: false,
            })
            .await
            .unwrap();
        assert_eq!(outcome.status, "launched");
        assert_eq!(outcome.tier, CodeTier::High);
        assert_eq!(outcome.model, "antigravity:gemini-4-neon");
        assert_eq!(worker.call_count(), 1);
        let rec = store.get_code_issue_launch("acme/app", 7).unwrap().unwrap();
        assert_eq!(rec.tier, "high");

        // Open PR conflict unless force=true.
        let err = engine
            .launch_issue(LaunchIssueOptions {
                repo: "acme/app".to_string(),
                issue_number: 8,
                tier: TierPreference::Auto,
                dry_run: false,
                force: false,
            })
            .await
            .unwrap_err();
        assert!(err.to_string().contains("already has an open PR (#55)"));
        assert!(err.to_string().contains("force=true"));

        let forced = engine
            .launch_issue(LaunchIssueOptions {
                repo: "acme/app".to_string(),
                issue_number: 8,
                tier: TierPreference::Auto,
                dry_run: false,
                force: true,
            })
            .await
            .unwrap();
        assert_eq!(forced.status, "launched");
        assert_eq!(forced.tier, CodeTier::Low);

        // Cooldown is bypassed by a manual launch, and dry_run doesn't call worker/persist.
        let calls = worker.call_count();
        let dry = engine
            .launch_issue(LaunchIssueOptions {
                repo: "acme/app".to_string(),
                issue_number: 7,
                tier: TierPreference::Low,
                dry_run: true,
                force: false,
            })
            .await
            .unwrap();
        assert_eq!(dry.status, "dry_run");
        assert_eq!(worker.call_count(), calls);
        let again = engine
            .launch_issue(LaunchIssueOptions {
                repo: "acme/app".to_string(),
                issue_number: 7,
                tier: TierPreference::Auto,
                dry_run: false,
                force: false,
            })
            .await
            .unwrap();
        assert_eq!(again.status, "launched");
        assert_eq!(worker.call_count(), calls + 1);
        assert_eq!(
            store
                .get_code_issue_launch("acme/app", 7)
                .unwrap()
                .unwrap()
                .launch_count,
            2
        );
        let _ = with_pr;
    }

    fn branch(name: &str, protected: bool, days_ago: i64) -> TrackedBranch {
        TrackedBranch {
            name: name.to_string(),
            protected,
            committed_at: Some(Utc::now() - Duration::days(days_ago)),
        }
    }

    fn pr_summary(
        number: u64,
        head_ref: &str,
        state: TrackedPrState,
        days_ago: i64,
    ) -> TrackedPullRequestSummary {
        TrackedPullRequestSummary {
            number,
            head_ref: head_ref.to_string(),
            state,
            updated_at: Some(Utc::now() - Duration::days(days_ago)),
        }
    }

    #[tokio::test]
    async fn cleanup_branch_guardrails_and_actions() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let mut snap = snapshot("acme/app", Vec::new());
        snap.default_branch = "t3/default".to_string();
        let tracker = Arc::new(
            MockTracker::new()
                .with_snapshot(snap)
                .with_branches(
                    "acme/app",
                    vec![
                        branch("t3/default", false, 30),
                        branch("t3/protected", true, 30),
                        branch("feature/unrelated", false, 30),
                        branch("t3/merged", false, 1),
                        branch("t3/open", false, 30),
                        branch("t3/orphan-old", false, 10),
                        branch("t3/orphan-recent", false, 1),
                        branch("t3/closed-old", false, 30),
                        branch("screenshots/pr-5", false, 1),
                        branch("screenshots/pr-6", false, 30),
                        branch("screenshots/pr-7", false, 30),
                        branch("screenshots/pr-abc", false, 30),
                    ],
                )
                .with_prs(
                    "acme/app",
                    vec![
                        pr_summary(1, "t3/merged", TrackedPrState::Merged, 1),
                        pr_summary(2, "t3/open", TrackedPrState::Open, 30),
                        pr_summary(3, "t3/closed-old", TrackedPrState::Closed, 9),
                        pr_summary(5, "old/branch", TrackedPrState::Merged, 1),
                        pr_summary(6, "other", TrackedPrState::Open, 1),
                    ],
                ),
        );
        let worker: Arc<dyn CodeWorker> = Arc::new(MockWorker::new());
        let mut cfg = code_config(&[("acme/app", "app")]);
        cfg.cleanup.mode = CodeCleanupMode::Apply;
        cfg.cleanup.orphan_after_days = 7;
        let engine = engine_with(store, tracker.clone(), worker, cfg.clone());

        let report = engine
            .cleanup_branches(CleanupOptions::default())
            .await
            .unwrap();
        assert_eq!(report.mode, "apply");
        assert!(!report.dry_run);
        let deleted_branches: Vec<&str> = report
            .entries
            .iter()
            .filter(|e| e.action == BranchCleanupAction::Deleted)
            .map(|e| e.branch.as_str())
            .collect();
        assert_eq!(
            deleted_branches,
            vec![
                "t3/merged",
                "t3/orphan-old",
                "t3/closed-old",
                "screenshots/pr-5"
            ]
        );
        assert_eq!(report.deleted_count, 4);
        let merged_reason = report
            .entries
            .iter()
            .find(|e| e.branch == "t3/merged")
            .unwrap();
        assert_eq!(merged_reason.reason, "PR #1 merged");
        let orphan_reason = report
            .entries
            .iter()
            .find(|e| e.branch == "t3/orphan-old")
            .unwrap();
        assert_eq!(orphan_reason.reason, "Orphan/closed > 7d");
        let shot_reason = report
            .entries
            .iter()
            .find(|e| e.branch == "screenshots/pr-5")
            .unwrap();
        assert_eq!(shot_reason.reason, "PR #5 merged/closed");
        assert_eq!(tracker.deleted.lock().unwrap().len(), 4);

        // Force dry-run previews without deleting.
        let preview = engine
            .cleanup_branches(CleanupOptions {
                force_dry_run: true,
                repo_filter: None,
            })
            .await
            .unwrap();
        assert!(preview.dry_run);
        assert_eq!(preview.mode, "dry_run");
        assert_eq!(preview.deleted_count, 0);
        assert_eq!(preview.would_delete_count, 4);
        assert!(
            preview
                .entries
                .iter()
                .all(|e| e.action == BranchCleanupAction::WouldDelete)
        );
        assert_eq!(tracker.deleted.lock().unwrap().len(), 4);

        // Off mode returns an empty report.
        let mut off_cfg = cfg.clone();
        off_cfg.cleanup.mode = CodeCleanupMode::Off;
        let off_engine = engine_with(
            ProfileStore::open(&dir.path().join("state2.db")).unwrap(),
            tracker.clone(),
            Arc::new(MockWorker::new()),
            off_cfg,
        );
        let off = off_engine
            .cleanup_branches(CleanupOptions {
                force_dry_run: true,
                repo_filter: None,
            })
            .await
            .unwrap();
        assert_eq!(off.mode, "off");
        assert!(off.entries.is_empty());
    }

    #[test]
    fn renders_markdown_only_when_there_is_something_to_report() {
        let now = DateTime::parse_from_rfc3339("2026-12-23T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let empty = CodeCycleReport {
            dry_run: false,
            scanned_repos: 1,
            launched: Vec::new(),
            remaining_eligible: Vec::new(),
            repo_errors: Vec::new(),
            cleanup: None,
            markdown: String::new(),
        };
        assert_eq!(CodeEngine::render_cycle_markdown(&empty, now), "");

        let dry_cleanup = CleanupReport {
            mode: "dry_run".to_string(),
            dry_run: true,
            deleted_count: 0,
            would_delete_count: 2,
            error_count: 0,
            entries: vec![BranchCleanupEntry {
                repo: "acme/app".to_string(),
                branch: "t3/x".to_string(),
                reason: "Orphan/closed > 7d".to_string(),
                action: BranchCleanupAction::WouldDelete,
                error: None,
            }],
        };
        let silent = CodeCycleReport {
            cleanup: Some(dry_cleanup.clone()),
            ..empty.clone()
        };
        assert_eq!(CodeEngine::render_cycle_markdown(&silent, now), "");

        let applied_cleanup = CleanupReport {
            mode: "apply".to_string(),
            dry_run: false,
            deleted_count: 1,
            would_delete_count: 0,
            error_count: 0,
            entries: vec![BranchCleanupEntry {
                repo: "acme/app".to_string(),
                branch: "t3/merged".to_string(),
                reason: "PR #1 merged".to_string(),
                action: BranchCleanupAction::Deleted,
                error: None,
            }],
        };
        let report = CodeCycleReport {
            dry_run: true,
            scanned_repos: 2,
            launched: vec![
                CodeLaunchOutcome {
                    repo: "acme/app".to_string(),
                    issue_number: 12,
                    issue_title: "Add feature".to_string(),
                    issue_url: "https://github.com/acme/app/issues/12".to_string(),
                    t3_project: "app".to_string(),
                    tier: CodeTier::Low,
                    model: "opencode:deepseek".to_string(),
                    dry_run: false,
                    is_relaunch: true,
                    human_comments_count: 3,
                    status: "launched".to_string(),
                    environment_id: Some("env-1".to_string()),
                    thread_id: Some("thr-1".to_string()),
                    thread_url: Some("https://app.t3.codes/threads/env-1/thr-1".to_string()),
                    error: None,
                },
                CodeLaunchOutcome {
                    repo: "acme/app".to_string(),
                    issue_number: 13,
                    issue_title: "Broken".to_string(),
                    issue_url: "https://github.com/acme/app/issues/13".to_string(),
                    t3_project: "app".to_string(),
                    tier: CodeTier::High,
                    model: "antigravity:gemini-4-neon".to_string(),
                    dry_run: false,
                    is_relaunch: false,
                    human_comments_count: 0,
                    status: "failed".to_string(),
                    environment_id: None,
                    thread_id: None,
                    thread_url: None,
                    error: Some("timeout".to_string()),
                },
            ],
            remaining_eligible: vec![EvaluatedIssue {
                repo: "acme/app".to_string(),
                t3_project: "app".to_string(),
                base_ref: "origin/main".to_string(),
                number: 14,
                title: "Waiting".to_string(),
                url: "https://github.com/acme/app/issues/14".to_string(),
                author: "alice".to_string(),
                labels: Vec::new(),
                status: CodeIssueStatus::Eligible,
                status_reason: None,
                tier: CodeTier::Low,
                model: "opencode:deepseek".to_string(),
                human_comments_count: 0,
                last_human_comment_author: None,
                last_human_comment_at: None,
                open_pr_number: None,
                open_pr_url: None,
                blocked_by: Vec::new(),
                launched_at: None,
                launch_count: 0,
                environment_id: None,
                thread_id: None,
                thread_url: None,
                last_error: None,
                is_relaunch: false,
            }],
            repo_errors: vec!["acme/nope: boom".to_string()],
            cleanup: Some(applied_cleanup),
            markdown: String::new(),
        };
        let md = CodeEngine::render_cycle_markdown(&report, now);
        assert!(md.starts_with("# Code — 23/12/2026 (dry-run)"));
        assert!(
            md.contains("- [acme/app#12](https://github.com/acme/app/issues/12) — Add feature")
        );
        assert!(md.contains("[thr-1](https://app.t3.codes/threads/env-1/thr-1)"));
        assert!(md.contains("`low` · 3 msg"));
        assert!(md.contains("🔁 relance"));
        assert!(md.contains("❌ timeout"));
        assert!(md.contains("## Reste en file"));
        assert!(md.contains("| Issue | Projet | Tier | Statut |"));
        assert!(md.contains(
            "| [acme/app#14](https://github.com/acme/app/issues/14) | app | low | eligible |"
        ));
        assert!(md.contains("## Nettoyage branches"));
        assert!(md.contains("- acme/app: `t3/merged` — PR #1 merged"));
        assert!(md.contains("## Erreurs scan"));
        assert!(md.contains("- acme/nope: boom"));

        let errored_cleanup = CleanupReport {
            mode: "apply".to_string(),
            dry_run: false,
            deleted_count: 0,
            would_delete_count: 0,
            error_count: 1,
            entries: vec![BranchCleanupEntry {
                repo: "acme/app".to_string(),
                branch: "*".to_string(),
                reason: "Repository scan failed".to_string(),
                action: BranchCleanupAction::Error,
                error: Some("boom".to_string()),
            }],
        };
        let errored_report = CodeCycleReport {
            cleanup: Some(errored_cleanup),
            ..empty.clone()
        };
        let md = CodeEngine::render_cycle_markdown(&errored_report, now);
        assert!(md.contains("## Nettoyage branches"));
        assert!(md.contains("boom"));
    }

    #[test]
    fn renovate_dependency_dashboard_detection_matches_only_dashboard_noise() {
        let dashboard = TrackedIssue {
            number: 7,
            title: "Dependency Dashboard".to_string(),
            url: "https://github.com/acme/app/issues/7".to_string(),
            author: "renovate".to_string(),
            author_is_bot: true,
            labels: Vec::new(),
            blocked_by_open: Vec::new(),
            linked_open_prs: Vec::new(),
            human_comments_count: 0,
            last_human_comment: None,
        };
        assert!(is_renovate_dependency_dashboard(&dashboard));

        let regular_bot = TrackedIssue {
            title: "Bump serde".to_string(),
            ..dashboard.clone()
        };
        assert!(!is_renovate_dependency_dashboard(&regular_bot));

        let human_issue = TrackedIssue {
            author: "alice".to_string(),
            author_is_bot: false,
            title: "Dependency Dashboard redesign".to_string(),
            ..dashboard
        };
        assert!(!is_renovate_dependency_dashboard(&human_issue));
    }
}
