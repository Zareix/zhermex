use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
use zhermex_core::{Result, ZhermexError};

use crate::state::ProfileStore;

/// Persisted launch history row for a tracked issue (`code_issue_launches`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct CodeIssueLaunchRecord {
    pub id: String,
    pub repo: String,
    pub issue_number: u64,
    pub issue_title: String,
    pub issue_url: String,
    /// `"launched"` or `"failed"`.
    pub status: String,
    /// `"low"` or `"high"`.
    pub tier: String,
    pub model: String,
    pub t3_project: String,
    pub environment_id: Option<String>,
    pub thread_id: Option<String>,
    pub error: Option<String>,
    pub launched_at: String,
    pub last_human_comment_at: Option<String>,
    pub launch_count: u32,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct UpsertCodeLaunchInput {
    pub repo: String,
    pub issue_number: u64,
    pub issue_title: String,
    pub issue_url: String,
    pub status: String,
    pub tier: String,
    pub model: String,
    pub t3_project: String,
    pub environment_id: Option<String>,
    pub thread_id: Option<String>,
    pub error: Option<String>,
    pub launched_at: Option<String>,
    pub last_human_comment_at: Option<String>,
}

/// Persisted launch history row for a free coding thread (`code_thread_launches`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct CodeThreadLaunchRecord {
    pub id: String,
    pub repo: String,
    pub t3_project: String,
    pub title: String,
    pub prompt: String,
    /// `"launched"`, `"failed"`, or `"settled"`.
    pub status: String,
    /// `"low"` or `"high"`.
    pub tier: String,
    pub model: String,
    pub base_ref: String,
    pub environment_id: Option<String>,
    pub thread_id: Option<String>,
    pub error: Option<String>,
    pub launched_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct InsertCodeThreadLaunchInput {
    pub repo: String,
    pub t3_project: String,
    pub title: String,
    pub prompt: String,
    pub status: String,
    pub tier: String,
    pub model: String,
    pub base_ref: String,
    pub environment_id: Option<String>,
    pub thread_id: Option<String>,
    pub error: Option<String>,
    pub launched_at: Option<String>,
}

impl ProfileStore {
    pub fn list_code_issue_launches(
        &self,
        repo: Option<&str>,
    ) -> Result<Vec<CodeIssueLaunchRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut out = Vec::new();
        if let Some(repo_filter) = repo {
            let mut stmt = conn
                .prepare(
                    "SELECT id, repo, issue_number, issue_title, issue_url, status, tier, model,
                            t3_project, environment_id, thread_id, error, launched_at,
                            last_human_comment_at, launch_count, updated_at
                     FROM code_issue_launches
                     WHERE repo = ?1
                     ORDER BY updated_at DESC",
                )
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![repo_filter], map_launch_row)
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            for row in rows {
                out.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
            }
        } else {
            let mut stmt = conn
                .prepare(
                    "SELECT id, repo, issue_number, issue_title, issue_url, status, tier, model,
                            t3_project, environment_id, thread_id, error, launched_at,
                            last_human_comment_at, launch_count, updated_at
                     FROM code_issue_launches
                     ORDER BY updated_at DESC",
                )
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map([], map_launch_row)
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            for row in rows {
                out.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
            }
        }
        Ok(out)
    }

    pub fn get_code_issue_launch(
        &self,
        repo: &str,
        issue_number: u64,
    ) -> Result<Option<CodeIssueLaunchRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.query_row(
            "SELECT id, repo, issue_number, issue_title, issue_url, status, tier, model,
                    t3_project, environment_id, thread_id, error, launched_at,
                    last_human_comment_at, launch_count, updated_at
             FROM code_issue_launches
             WHERE repo = ?1 AND issue_number = ?2",
            params![repo, issue_number as i64],
            map_launch_row,
        )
        .optional()
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    /// Inserts or updates a launch record for `(repo, issue_number)`.
    /// Increments `launch_count` on every attempt and preserves previous
    /// `environment_id`/`thread_id` if a subsequent retry fails before receiving new IDs.
    pub fn record_code_issue_launch(
        &self,
        input: UpsertCodeLaunchInput,
    ) -> Result<CodeIssueLaunchRecord> {
        let now = Utc::now().to_rfc3339();
        let launched_at = input.launched_at.unwrap_or_else(|| now.clone());
        let id = Uuid::now_v7().to_string();

        {
            let conn = self.conn.lock().expect("state db mutex poisoned");
            conn.execute(
                "INSERT INTO code_issue_launches (
                    id, repo, issue_number, issue_title, issue_url, status, tier, model,
                    t3_project, environment_id, thread_id, error, launched_at,
                    last_human_comment_at, launch_count, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 1, ?15)
                 ON CONFLICT(repo, issue_number) DO UPDATE SET
                    issue_title = excluded.issue_title,
                    issue_url = excluded.issue_url,
                    status = excluded.status,
                    tier = excluded.tier,
                    model = excluded.model,
                    t3_project = excluded.t3_project,
                    environment_id = COALESCE(excluded.environment_id, code_issue_launches.environment_id),
                    thread_id = COALESCE(excluded.thread_id, code_issue_launches.thread_id),
                    error = excluded.error,
                    launched_at = excluded.launched_at,
                    last_human_comment_at = COALESCE(excluded.last_human_comment_at, code_issue_launches.last_human_comment_at),
                    launch_count = code_issue_launches.launch_count + 1,
                    updated_at = excluded.updated_at",
                params![
                    id,
                    input.repo,
                    input.issue_number as i64,
                    input.issue_title,
                    input.issue_url,
                    input.status,
                    input.tier,
                    input.model,
                    input.t3_project,
                    input.environment_id,
                    input.thread_id,
                    input.error,
                    launched_at,
                    input.last_human_comment_at,
                    now,
                ],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        }

        self.get_code_issue_launch(&input.repo, input.issue_number)?
            .ok_or_else(|| ZhermexError::Storage("failed to reload code issue launch".to_string()))
    }

    /// Inserts a new free coding thread launch entry into `code_thread_launches`.
    pub fn insert_code_thread_launch(
        &self,
        input: InsertCodeThreadLaunchInput,
    ) -> Result<CodeThreadLaunchRecord> {
        let now = Utc::now().to_rfc3339();
        let launched_at = input.launched_at.unwrap_or_else(|| now.clone());
        let id = Uuid::now_v7().to_string();

        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "INSERT INTO code_thread_launches (
                id, repo, t3_project, title, prompt, status, tier, model,
                base_ref, environment_id, thread_id, error, launched_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                id,
                input.repo,
                input.t3_project,
                input.title,
                input.prompt,
                input.status,
                input.tier,
                input.model,
                input.base_ref,
                input.environment_id,
                input.thread_id,
                input.error,
                launched_at,
                now,
            ],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(CodeThreadLaunchRecord {
            id,
            repo: input.repo,
            t3_project: input.t3_project,
            title: input.title,
            prompt: input.prompt,
            status: input.status,
            tier: input.tier,
            model: input.model,
            base_ref: input.base_ref,
            environment_id: input.environment_id,
            thread_id: input.thread_id,
            error: input.error,
            launched_at,
            updated_at: now,
        })
    }

    /// Lists persisted free coding thread launches, most recent first.
    /// Settled rows are excluded unless `include_settled` is true.
    pub fn list_code_thread_launches(
        &self,
        repo: Option<&str>,
        limit: Option<usize>,
        include_settled: bool,
    ) -> Result<Vec<CodeThreadLaunchRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let limit = limit.unwrap_or(50).clamp(1, 200) as i64;
        let settled_clause = if include_settled {
            ""
        } else {
            " AND status != 'settled'"
        };
        let mut out = Vec::new();
        if let Some(repo_filter) = repo.map(str::trim).filter(|s| !s.is_empty()) {
            let sql = format!(
                "SELECT id, repo, t3_project, title, prompt, status, tier, model,
                        base_ref, environment_id, thread_id, error, launched_at, updated_at
                 FROM code_thread_launches
                 WHERE LOWER(repo) = LOWER(?1){settled_clause}
                 ORDER BY launched_at DESC, id DESC
                 LIMIT ?2"
            );
            let mut stmt = conn
                .prepare(&sql)
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![repo_filter, limit], map_thread_launch_row)
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            for row in rows {
                out.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
            }
        } else {
            let sql = format!(
                "SELECT id, repo, t3_project, title, prompt, status, tier, model,
                        base_ref, environment_id, thread_id, error, launched_at, updated_at
                 FROM code_thread_launches
                 WHERE 1 = 1{settled_clause}
                 ORDER BY launched_at DESC, id DESC
                 LIMIT ?1"
            );
            let mut stmt = conn
                .prepare(&sql)
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![limit], map_thread_launch_row)
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            for row in rows {
                out.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
            }
        }
        Ok(out)
    }

    /// Marks a previously launched thread row as settled, refreshing `updated_at`.
    pub fn mark_code_thread_launch_settled(&self, id: &str) -> Result<bool> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let changed = conn
            .execute(
                "UPDATE code_thread_launches
                 SET status = 'settled', updated_at = ?1
                 WHERE id = ?2 AND status = 'launched'",
                params![now, id],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(changed > 0)
    }
}

fn map_thread_launch_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CodeThreadLaunchRecord> {
    Ok(CodeThreadLaunchRecord {
        id: row.get(0)?,
        repo: row.get(1)?,
        t3_project: row.get(2)?,
        title: row.get(3)?,
        prompt: row.get(4)?,
        status: row.get(5)?,
        tier: row.get(6)?,
        model: row.get(7)?,
        base_ref: row.get(8)?,
        environment_id: row.get(9)?,
        thread_id: row.get(10)?,
        error: row.get(11)?,
        launched_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

fn map_launch_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CodeIssueLaunchRecord> {
    let issue_num: i64 = row.get(2)?;
    let launch_count: i64 = row.get(14)?;
    Ok(CodeIssueLaunchRecord {
        id: row.get(0)?,
        repo: row.get(1)?,
        issue_number: issue_num.max(0) as u64,
        issue_title: row.get(3)?,
        issue_url: row.get(4)?,
        status: row.get(5)?,
        tier: row.get(6)?,
        model: row.get(7)?,
        t3_project: row.get(8)?,
        environment_id: row.get(9)?,
        thread_id: row.get(10)?,
        error: row.get(11)?,
        launched_at: row.get(12)?,
        last_human_comment_at: row.get(13)?,
        launch_count: launch_count.max(0) as u32,
        updated_at: row.get(15)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn upserts_and_lists_code_issue_launches() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();

        let first = store
            .record_code_issue_launch(UpsertCodeLaunchInput {
                repo: "Zareix/zhermex".to_string(),
                issue_number: 68,
                issue_title: "Integrate Code".to_string(),
                issue_url: "https://github.com/Zareix/zhermex/issues/68".to_string(),
                status: "launched".to_string(),
                tier: "high".to_string(),
                model: "antigravity:gemini-4-neon".to_string(),
                t3_project: "zhermex".to_string(),
                environment_id: Some("env-1".to_string()),
                thread_id: Some("thr-1".to_string()),
                error: None,
                launched_at: Some("2026-12-20T08:00:00Z".to_string()),
                last_human_comment_at: Some("2026-12-19T12:00:00Z".to_string()),
            })
            .unwrap();
        assert_eq!(first.launch_count, 1);
        assert_eq!(first.environment_id.as_deref(), Some("env-1"));
        assert_eq!(first.thread_id.as_deref(), Some("thr-1"));

        // Failed relaunch keeps previous thread link and increments launch_count
        let second = store
            .record_code_issue_launch(UpsertCodeLaunchInput {
                repo: "Zareix/zhermex".to_string(),
                issue_number: 68,
                issue_title: "Integrate Code".to_string(),
                issue_url: "https://github.com/Zareix/zhermex/issues/68".to_string(),
                status: "failed".to_string(),
                tier: "low".to_string(),
                model: "opencode:opencode-go/deepseek-v4.1-flash".to_string(),
                t3_project: "zhermex".to_string(),
                environment_id: None,
                thread_id: None,
                error: Some("RPC timeout".to_string()),
                launched_at: Some("2026-12-21T08:00:00Z".to_string()),
                last_human_comment_at: None,
            })
            .unwrap();
        assert_eq!(second.launch_count, 2);
        assert_eq!(second.status, "failed");
        assert_eq!(second.error.as_deref(), Some("RPC timeout"));
        assert_eq!(second.environment_id.as_deref(), Some("env-1"));
        assert_eq!(second.thread_id.as_deref(), Some("thr-1"));

        let all = store.list_code_issue_launches(None).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(
            store
                .list_code_issue_launches(Some("Zareix/other"))
                .unwrap()
                .len(),
            0
        );
    }

    #[test]
    fn inserts_and_lists_code_thread_launches() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();

        let first = store
            .insert_code_thread_launch(InsertCodeThreadLaunchInput {
                repo: "Zareix/zhermex".to_string(),
                t3_project: "zhermex".to_string(),
                title: "Prepare release 1.18.0".to_string(),
                prompt: "$commit-release prépare la release 1.18.0".to_string(),
                status: "launched".to_string(),
                tier: "low".to_string(),
                model: "opencode:opencode-go/deepseek-v4.1-flash".to_string(),
                base_ref: "origin/main".to_string(),
                environment_id: Some("env-1".to_string()),
                thread_id: Some("thr-1".to_string()),
                error: None,
                launched_at: Some("2026-12-23T09:00:00Z".to_string()),
            })
            .unwrap();
        let second = store
            .insert_code_thread_launch(InsertCodeThreadLaunchInput {
                repo: "Zareix/other".to_string(),
                t3_project: "other".to_string(),
                title: "Update deps".to_string(),
                prompt: "$update-deps".to_string(),
                status: "failed".to_string(),
                tier: "high".to_string(),
                model: "antigravity:gemini-4-neon".to_string(),
                base_ref: "origin/main".to_string(),
                environment_id: None,
                thread_id: None,
                error: Some("T3 unreachable".to_string()),
                launched_at: Some("2026-12-23T10:00:00Z".to_string()),
            })
            .unwrap();

        let all = store.list_code_thread_launches(None, None, false).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, second.id);
        assert_eq!(all[1].id, first.id);

        let filtered = store
            .list_code_thread_launches(Some("zareix/zhermex"), None, false)
            .unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, first.id);
        assert_eq!(
            filtered[0].prompt,
            "$commit-release prépare la release 1.18.0"
        );

        assert!(store.mark_code_thread_launch_settled(&first.id).unwrap());
        assert!(!store.mark_code_thread_launch_settled(&first.id).unwrap());
        let active = store.list_code_thread_launches(None, None, false).unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, second.id);
        let all = store.list_code_thread_launches(None, None, true).unwrap();
        assert_eq!(all.len(), 2);
        let settled = all.iter().find(|r| r.id == first.id).unwrap();
        assert_eq!(settled.status, "settled");
        assert_ne!(settled.updated_at, first.updated_at);
    }
}
