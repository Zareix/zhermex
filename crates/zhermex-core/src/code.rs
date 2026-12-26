use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::error::Result;

/// Resolved execution tier for a code issue or free thread.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CodeTier {
    #[default]
    Low,
    High,
}

impl CodeTier {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::High => "high",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "high" => Self::High,
            _ => Self::Low,
        }
    }
}

/// Optional tier override when triggering a run or single-issue launch.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TierPreference {
    #[default]
    Auto,
    Low,
    High,
}

impl TierPreference {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Low => "low",
            Self::High => "high",
        }
    }
}

/// Evaluated lifecycle status of an open tracked issue.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CodeIssueStatus {
    /// Ready to be picked up automatically by the next run.
    Eligible,
    /// Previously launched, but a newer human comment makes it eligible for immediate relaunch.
    RelaunchDue,
    /// Already launched within the cooldown window.
    Launched,
    /// An open pull request is already linked to this issue.
    PrOpen,
    /// Last launch attempt failed.
    Failed,
    /// Excluded by author bot check or skip labels.
    Skipped,
    /// Blocked by another still-open issue.
    Blocked,
}

impl CodeIssueStatus {
    pub fn is_active(&self) -> bool {
        !matches!(self, Self::Skipped | Self::Blocked)
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Eligible => "eligible",
            Self::RelaunchDue => "relaunch_due",
            Self::Launched => "launched",
            Self::PrOpen => "pr_open",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
            Self::Blocked => "blocked",
        }
    }
}

/// A comment fetched from a `CodeTracker` (e.g. GitHub issue comment).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct TrackedComment {
    pub author: String,
    pub is_bot: bool,
    pub created_at: DateTime<Utc>,
}

/// An open pull request / merge request linked to a repository.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct TrackedOpenPr {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub head_ref: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub closing_issue_numbers: Vec<u64>,
}

/// An open issue fetched from a `CodeTracker`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct TrackedIssue {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub author: String,
    pub author_is_bot: bool,
    #[serde(default)]
    pub labels: Vec<String>,
    /// Open issue numbers that block this issue (`blockedBy`).
    #[serde(default)]
    pub blocked_by_open: Vec<u64>,
    /// Open PRs explicitly linked via tracker closing references.
    #[serde(default)]
    pub linked_open_prs: Vec<TrackedOpenPr>,
    /// Total count of non-bot comments among the inspected window.
    pub human_comments_count: usize,
    /// Most recent non-bot comment (among the inspected window).
    pub last_human_comment: Option<TrackedComment>,
}

/// Live snapshot of a single repository returned by `CodeTracker::scan_repo`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrackedRepoSnapshot {
    pub repo: String,
    pub default_branch: String,
    pub issues: Vec<TrackedIssue>,
    pub open_prs: Vec<TrackedOpenPr>,
}

/// Request sent to a `CodeWorker` to launch a coding task for an issue.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkerLaunchRequest {
    /// Target workspace / project name inside the worker (e.g. `t3_project`).
    pub project: String,
    /// Human-readable session/thread title.
    pub title: String,
    /// Full prompt passed to the worker.
    pub prompt: String,
    /// Worker model identifier (e.g. `antigravity:gemini-4-neon`).
    pub model: String,
    /// Git base ref for worktree creation (e.g. `origin/main`).
    pub base_ref: String,
}

/// Receipt returned by a `CodeWorker` once a coding task has been launched.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkerLaunchResult {
    pub environment_id: String,
    pub thread_id: String,
    pub session_url: Option<String>,
}

/// Normalized lifecycle state of a worker thread, used to prune finished launches.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkerThreadState {
    /// At least one run is non-terminal or a runtime request is pending.
    Active,
    /// Every run is terminal and no runtime request is pending.
    Settled,
    /// Worker unreachable, thread missing, or unexpected payload; never hide the row.
    Unknown,
}

/// Connectivity diagnostic for a `CodeTracker` backend.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct TrackerConnectionStatus {
    pub ok: bool,
    pub kind: String,
    pub identity: Option<String>,
    pub detail: Option<String>,
    pub error: Option<String>,
}

/// Connectivity diagnostic for a `CodeWorker` backend.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct WorkerConnectionStatus {
    pub ok: bool,
    pub kind: String,
    pub identity: Option<String>,
    pub detail: Option<String>,
    pub error: Option<String>,
}

/// Combined connectivity test response returned by `POST /api/v1/code/test`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct CodeTestResult {
    pub tracker: TrackerConnectionStatus,
    pub worker: WorkerConnectionStatus,
}

/// Generic interface for an issue / pull-request tracker (e.g. GitHub, GitLab, Forgejo).
#[async_trait]
pub trait CodeTracker: Send + Sync {
    /// Short provider identifier (e.g. `"github"`).
    fn kind(&self) -> &'static str;

    /// Verifies API reachability and authentication.
    async fn test_connection(&self) -> Result<TrackerConnectionStatus>;

    /// Fetches default branch, open issues, linked PRs, blockers, and recent human comments.
    async fn scan_repo(&self, repo: &str) -> Result<TrackedRepoSnapshot>;
}

/// A skill loaded by a `CodeWorker` provider (used for `$skill` mentions).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct WorkerSkillInfo {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

/// Generic interface for an external coding agent worker (e.g. T3 Code).
#[async_trait]
pub trait CodeWorker: Send + Sync {
    /// Short provider identifier (e.g. `"t3_code"`).
    fn kind(&self) -> &'static str;

    /// Verifies API/WebSocket reachability and authentication.
    async fn test_connection(&self) -> Result<WorkerConnectionStatus>;

    /// Launches a new coding session/thread for the requested task.
    async fn launch_issue(&self, req: &WorkerLaunchRequest) -> Result<WorkerLaunchResult>;

    /// Builds a clickable web URL for a previously persisted worker thread.
    fn build_session_url(&self, environment_id: &str, thread_id: &str) -> Option<String>;

    /// Lists skills exposed by the worker for an optional project and provider instance.
    async fn list_skills(
        &self,
        _project: Option<&str>,
        _provider_instance: Option<&str>,
    ) -> Result<Vec<WorkerSkillInfo>> {
        Ok(Vec::new())
    }

    /// Reads the normalized state of a previously launched worker thread.
    async fn thread_state(&self, _thread_id: &str) -> WorkerThreadState {
        WorkerThreadState::Unknown
    }
}

/// Merged live issue + SQLite launch history view returned by scan / API / UI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct EvaluatedIssue {
    pub repo: String,
    pub t3_project: String,
    pub base_ref: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub author: String,
    pub labels: Vec<String>,
    pub status: CodeIssueStatus,
    pub status_reason: Option<String>,
    pub tier: CodeTier,
    pub model: String,
    pub human_comments_count: usize,
    pub last_human_comment_author: Option<String>,
    pub last_human_comment_at: Option<String>,
    pub open_pr_number: Option<u64>,
    pub open_pr_url: Option<String>,
    pub blocked_by: Vec<u64>,
    pub launched_at: Option<String>,
    pub launch_count: u32,
    pub environment_id: Option<String>,
    pub thread_id: Option<String>,
    pub thread_url: Option<String>,
    pub last_error: Option<String>,
    pub is_relaunch: bool,
}

/// Outcome of launching (or simulating in dry-run) a single issue.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct CodeLaunchOutcome {
    pub repo: String,
    pub issue_number: u64,
    pub issue_title: String,
    pub issue_url: String,
    pub t3_project: String,
    pub tier: CodeTier,
    pub model: String,
    pub dry_run: bool,
    pub is_relaunch: bool,
    pub human_comments_count: usize,
    pub status: String,
    pub environment_id: Option<String>,
    pub thread_id: Option<String>,
    pub thread_url: Option<String>,
    pub error: Option<String>,
}

/// Full result of an automated or manual code orchestration cycle.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct CodeCycleReport {
    pub dry_run: bool,
    pub scanned_repos: usize,
    pub launched: Vec<CodeLaunchOutcome>,
    pub remaining_eligible: Vec<EvaluatedIssue>,
    pub repo_errors: Vec<String>,
    pub markdown: String,
}

/// Outcome of launching (or simulating in dry-run) a free coding thread.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct CodeThreadLaunchOutcome {
    pub id: Option<String>,
    pub repo: String,
    pub t3_project: String,
    pub title: String,
    pub prompt: String,
    pub tier: CodeTier,
    pub model: String,
    pub base_ref: String,
    pub dry_run: bool,
    pub status: String,
    pub environment_id: Option<String>,
    pub thread_id: Option<String>,
    pub thread_url: Option<String>,
    pub error: Option<String>,
    pub launched_at: Option<String>,
}

/// Persisted free coding thread launch entry enriched with its worker URL.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct CodeThreadLaunch {
    pub id: String,
    pub repo: String,
    pub t3_project: String,
    pub title: String,
    pub prompt: String,
    pub status: String,
    pub tier: CodeTier,
    pub model: String,
    pub base_ref: String,
    pub environment_id: Option<String>,
    pub thread_id: Option<String>,
    pub thread_url: Option<String>,
    pub error: Option<String>,
    pub launched_at: String,
    pub updated_at: String,
}
