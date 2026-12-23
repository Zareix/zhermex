use std::str::FromStr;

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use croner::Cron;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
use zhermex_core::{Result, ZhermexError};

use crate::state::{ProfileStore, SessionRecord};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CronKind {
    Prompt,
    Script,
    Code,
}

impl CronKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Prompt => "prompt",
            Self::Script => "script",
            Self::Code => "code",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "script" => Self::Script,
            "code" => Self::Code,
            _ => Self::Prompt,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CronNotifyPolicy {
    Never,
    #[default]
    OnError,
    OnOutput,
    Always,
}

impl CronNotifyPolicy {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::OnError => "on_error",
            Self::OnOutput => "on_output",
            Self::Always => "always",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "never" => Self::Never,
            "on_output" => Self::OnOutput,
            "always" => Self::Always,
            _ => Self::OnError,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CronPayload {
    Prompt {
        prompt: String,
        #[serde(default)]
        skills: Vec<String>,
        #[serde(default)]
        preflight: Option<String>,
        #[serde(default)]
        model_override: Option<String>,
    },
    Script {
        command: String,
        #[serde(default)]
        cwd: Option<String>,
    },
    Code {
        #[serde(default)]
        dry_run: bool,
        #[serde(default)]
        max_per_run: Option<usize>,
    },
}

impl CronPayload {
    pub fn kind(&self) -> CronKind {
        match self {
            Self::Prompt { .. } => CronKind::Prompt,
            Self::Script { .. } => CronKind::Script,
            Self::Code { .. } => CronKind::Code,
        }
    }

    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Prompt { prompt, .. } => {
                if prompt.trim().is_empty() {
                    return Err(ZhermexError::Validation(
                        "cron prompt must not be empty".to_string(),
                    ));
                }
            }
            Self::Script { command, .. } => {
                if command.trim().is_empty() {
                    return Err(ZhermexError::Validation(
                        "cron script command must not be empty".to_string(),
                    ));
                }
            }
            Self::Code { .. } => {}
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CronRecord {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub schedule: String,
    pub timezone: String,
    pub kind: CronKind,
    pub payload: CronPayload,
    pub notify_policy: CronNotifyPolicy,
    pub notifier_name: Option<String>,
    pub notify_group: Option<String>,
    pub hide_from_sessions: bool,
    pub next_run_at: Option<String>,
    pub last_run_at: Option<String>,
    pub last_status: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CronRunRecord {
    pub id: String,
    pub cron_id: String,
    pub run_id: Option<String>,
    pub session_id: Option<String>,
    pub status: String,
    pub exit_code: Option<i32>,
    pub output_excerpt: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CreateCronInput {
    pub name: String,
    pub enabled: bool,
    pub schedule: String,
    pub timezone: String,
    pub payload: CronPayload,
    pub notify_policy: CronNotifyPolicy,
    pub notifier_name: Option<String>,
    pub notify_group: Option<String>,
    pub hide_from_sessions: bool,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateCronInput {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub schedule: Option<String>,
    pub timezone: Option<String>,
    pub payload: Option<CronPayload>,
    pub notify_policy: Option<CronNotifyPolicy>,
    pub notifier_name: Option<Option<String>>,
    pub notify_group: Option<Option<String>>,
    pub hide_from_sessions: Option<bool>,
}

/// Validates a cron expression + IANA timezone and computes the next UTC run time.
pub fn compute_next_run(
    schedule: &str,
    timezone: &str,
    after_utc: DateTime<Utc>,
) -> Result<DateTime<Utc>> {
    let tz = Tz::from_str(timezone.trim()).map_err(|_| {
        ZhermexError::Validation(format!(
            "invalid timezone '{timezone}' (use IANA name like 'UTC' or 'Europe/Paris')"
        ))
    })?;
    let cron = Cron::from_str(schedule.trim()).map_err(|e| {
        ZhermexError::Validation(format!("invalid cron schedule '{schedule}': {e}"))
    })?;

    let after_tz = after_utc.with_timezone(&tz);
    let next_tz = cron
        .find_next_occurrence(&after_tz, false)
        .map_err(|e| ZhermexError::Validation(format!("no upcoming run for '{schedule}': {e}")))?;
    Ok(next_tz.with_timezone(&Utc))
}

impl ProfileStore {
    pub fn create_session_for_cron(
        &self,
        title: &str,
        cron_id: &str,
        model_override: Option<&str>,
    ) -> Result<SessionRecord> {
        let id = Uuid::now_v7().to_string();
        let now = Utc::now().to_rfc3339();
        let cleaned_model = model_override.map(str::trim).filter(|s| !s.is_empty());
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "INSERT INTO sessions (id, title, source, cron_id, model_override, created_at, updated_at)
             VALUES (?1, ?2, 'cron', ?3, ?4, ?5, ?5)",
            params![id, title, cron_id, cleaned_model, now],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(SessionRecord {
            id,
            title: title.to_string(),
            source: "cron".to_string(),
            cron_id: Some(cron_id.to_string()),
            model_override: cleaned_model.map(str::to_string),
            archived: false,
            summary: None,
            summary_through_message_id: None,
            created_at: now.clone(),
            updated_at: now,
            profile_slug: None,
        })
    }

    pub fn create_cron(&self, input: CreateCronInput) -> Result<CronRecord> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(ZhermexError::Validation(
                "cron name must not be empty".to_string(),
            ));
        }
        input.payload.validate()?;

        let schedule = input.schedule.trim();
        let timezone = if input.timezone.trim().is_empty() {
            "UTC"
        } else {
            input.timezone.trim()
        };
        let now_dt = Utc::now();
        let next_dt = compute_next_run(schedule, timezone, now_dt)?;
        let next_run_at = if input.enabled {
            Some(next_dt.to_rfc3339())
        } else {
            None
        };

        let id = Uuid::now_v7().to_string();
        let now = now_dt.to_rfc3339();
        let kind = input.payload.kind();
        let payload_json = serde_json::to_string(&input.payload)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let notifier = input
            .notifier_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let notify_group = input
            .notify_group
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "INSERT INTO crons (
                id, name, enabled, schedule, timezone, kind, payload_json,
                notify_policy, notifier_name, notify_group, hide_from_sessions,
                next_run_at, last_run_at, last_status, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, NULL, NULL, ?13, ?13)",
            params![
                id,
                name,
                if input.enabled { 1 } else { 0 },
                schedule,
                timezone,
                kind.as_str(),
                payload_json,
                input.notify_policy.as_str(),
                notifier,
                notify_group,
                if input.hide_from_sessions { 1 } else { 0 },
                next_run_at,
                now,
            ],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(CronRecord {
            id,
            name: name.to_string(),
            enabled: input.enabled,
            schedule: schedule.to_string(),
            timezone: timezone.to_string(),
            kind,
            payload: input.payload,
            notify_policy: input.notify_policy,
            notifier_name: notifier,
            notify_group,
            hide_from_sessions: input.hide_from_sessions,
            next_run_at,
            last_run_at: None,
            last_status: None,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn list_crons(&self) -> Result<Vec<CronRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT id, name, enabled, schedule, timezone, kind, payload_json,
                        notify_policy, notifier_name, notify_group, hide_from_sessions,
                        next_run_at, last_run_at, last_status, created_at, updated_at
                 FROM crons ORDER BY created_at DESC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map([], map_cron_row)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn get_cron(&self, id: &str) -> Result<Option<CronRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.query_row(
            "SELECT id, name, enabled, schedule, timezone, kind, payload_json,
                    notify_policy, notifier_name, notify_group, hide_from_sessions,
                    next_run_at, last_run_at, last_status, created_at, updated_at
             FROM crons WHERE id = ?1",
            params![id],
            map_cron_row,
        )
        .optional()
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    pub fn update_cron(&self, id: &str, patch: UpdateCronInput) -> Result<Option<CronRecord>> {
        let Some(existing) = self.get_cron(id)? else {
            return Ok(None);
        };

        let name = patch
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&existing.name)
            .to_string();
        let enabled = patch.enabled.unwrap_or(existing.enabled);
        let schedule = patch
            .schedule
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&existing.schedule)
            .to_string();
        let timezone = patch
            .timezone
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&existing.timezone)
            .to_string();
        let payload = patch.payload.unwrap_or(existing.payload);
        payload.validate()?;

        let notify_policy = patch.notify_policy.unwrap_or(existing.notify_policy);
        let notifier_name = match patch.notifier_name {
            Some(opt) => opt
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            None => existing.notifier_name,
        };
        let notify_group = match patch.notify_group {
            Some(opt) => opt
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            None => existing.notify_group,
        };
        let hide_from_sessions = patch
            .hide_from_sessions
            .unwrap_or(existing.hide_from_sessions);

        let now_dt = Utc::now();
        let next_dt = compute_next_run(&schedule, &timezone, now_dt)?;
        let next_run_at = if enabled {
            Some(next_dt.to_rfc3339())
        } else {
            None
        };

        let kind = payload.kind();
        let payload_json =
            serde_json::to_string(&payload).map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let now = now_dt.to_rfc3339();

        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "UPDATE crons
             SET name = ?1, enabled = ?2, schedule = ?3, timezone = ?4, kind = ?5,
                 payload_json = ?6, notify_policy = ?7, notifier_name = ?8,
                 notify_group = ?9, hide_from_sessions = ?10, next_run_at = ?11,
                 updated_at = ?12
             WHERE id = ?13",
            params![
                name,
                if enabled { 1 } else { 0 },
                schedule,
                timezone,
                kind.as_str(),
                payload_json,
                notify_policy.as_str(),
                notifier_name,
                notify_group,
                if hide_from_sessions { 1 } else { 0 },
                next_run_at,
                now,
                id,
            ],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        drop(conn);
        self.get_cron(id)
    }

    pub fn delete_cron(&self, id: &str) -> Result<bool> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let affected = conn
            .execute("DELETE FROM crons WHERE id = ?1", params![id])
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(affected > 0)
    }

    pub fn list_due_crons(&self, now_iso: &str) -> Result<Vec<CronRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT id, name, enabled, schedule, timezone, kind, payload_json,
                        notify_policy, notifier_name, notify_group, hide_from_sessions,
                        next_run_at, last_run_at, last_status, created_at, updated_at
                 FROM crons
                 WHERE enabled = 1 AND next_run_at IS NOT NULL AND next_run_at <= ?1
                 ORDER BY next_run_at ASC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(params![now_iso], map_cron_row)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn set_cron_next_run(&self, cron_id: &str, next_run_at: Option<&str>) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "UPDATE crons SET next_run_at = ?1, updated_at = ?2 WHERE id = ?3",
            params![next_run_at, now, cron_id],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn start_cron_run(
        &self,
        cron_id: &str,
        session_id: Option<&str>,
        run_id: Option<&str>,
    ) -> Result<CronRunRecord> {
        let id = Uuid::now_v7().to_string();
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "INSERT INTO cron_runs (id, cron_id, run_id, session_id, status, started_at)
             VALUES (?1, ?2, ?3, ?4, 'running', ?5)",
            params![id, cron_id, run_id, session_id, now],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        conn.execute(
            "UPDATE crons SET last_run_at = ?1, last_status = 'running', updated_at = ?1 WHERE id = ?2",
            params![now, cron_id],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(CronRunRecord {
            id,
            cron_id: cron_id.to_string(),
            run_id: run_id.map(str::to_string),
            session_id: session_id.map(str::to_string),
            status: "running".to_string(),
            exit_code: None,
            output_excerpt: None,
            started_at: now,
            finished_at: None,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn finish_cron_run(
        &self,
        cron_run_id: &str,
        cron_id: &str,
        status: &str,
        exit_code: Option<i32>,
        output_excerpt: Option<&str>,
        session_id: Option<&str>,
        run_id: Option<&str>,
        next_run_at: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let truncated = output_excerpt.map(|s| s.chars().take(4000).collect::<String>());
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "UPDATE cron_runs
             SET status = ?1, exit_code = ?2, output_excerpt = ?3,
                 session_id = COALESCE(?4, session_id), run_id = COALESCE(?5, run_id),
                 finished_at = ?6
             WHERE id = ?7",
            params![
                status,
                exit_code,
                truncated,
                session_id,
                run_id,
                now,
                cron_run_id,
            ],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        if let Some(next) = next_run_at {
            conn.execute(
                "UPDATE crons
                 SET last_status = ?1, last_run_at = ?2, next_run_at = ?3, updated_at = ?2
                 WHERE id = ?4",
                params![status, now, next, cron_id],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        } else {
            conn.execute(
                "UPDATE crons
                 SET last_status = ?1, last_run_at = ?2, updated_at = ?2
                 WHERE id = ?3",
                params![status, now, cron_id],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        }
        Ok(())
    }

    pub fn list_cron_runs(&self, cron_id: &str, limit: i64) -> Result<Vec<CronRunRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT id, cron_id, run_id, session_id, status, exit_code, output_excerpt,
                        started_at, finished_at
                 FROM cron_runs
                 WHERE cron_id = ?1
                 ORDER BY started_at DESC
                 LIMIT ?2",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(params![cron_id, limit], |row| {
                Ok(CronRunRecord {
                    id: row.get(0)?,
                    cron_id: row.get(1)?,
                    run_id: row.get(2)?,
                    session_id: row.get(3)?,
                    status: row.get(4)?,
                    exit_code: row.get(5)?,
                    output_excerpt: row.get(6)?,
                    started_at: row.get(7)?,
                    finished_at: row.get(8)?,
                })
            })
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }
}

fn map_cron_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CronRecord> {
    let enabled_int: i64 = row.get(2)?;
    let kind_str: String = row.get(5)?;
    let payload_json: String = row.get(6)?;
    let notify_str: String = row.get(7)?;
    let hide_from_sessions_int: i64 = row.get(10)?;
    let payload: CronPayload =
        serde_json::from_str(&payload_json).unwrap_or_else(|_| CronPayload::Script {
            command: String::new(),
            cwd: None,
        });

    Ok(CronRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        enabled: enabled_int != 0,
        schedule: row.get(3)?,
        timezone: row.get(4)?,
        kind: CronKind::from_db(&kind_str),
        payload,
        notify_policy: CronNotifyPolicy::from_db(&notify_str),
        notifier_name: row.get(8)?,
        notify_group: row.get(9)?,
        hide_from_sessions: hide_from_sessions_int != 0,
        next_run_at: row.get(11)?,
        last_run_at: row.get(12)?,
        last_status: row.get(13)?,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn cron_crud_and_timezone_scheduling_work() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();

        let next_paris = compute_next_run("0 8 * * *", "Europe/Paris", Utc::now()).unwrap();
        assert!(next_paris > Utc::now());

        let created = store
            .create_cron(CreateCronInput {
                name: "Morning brief".to_string(),
                enabled: true,
                schedule: "0 8 * * *".to_string(),
                timezone: "Europe/Paris".to_string(),
                payload: CronPayload::Prompt {
                    prompt: "Summarize today's tasks".to_string(),
                    skills: vec!["brief".to_string()],
                    preflight: Some("true".to_string()),
                    model_override: None,
                },
                notify_policy: CronNotifyPolicy::OnOutput,
                notifier_name: Some("bark".to_string()),
                notify_group: Some("Deals".to_string()),
                hide_from_sessions: false,
            })
            .unwrap();
        assert!(created.next_run_at.is_some());
        assert_eq!(created.kind, CronKind::Prompt);
        assert_eq!(created.notify_group.as_deref(), Some("Deals"));

        let paused = store
            .update_cron(
                &created.id,
                UpdateCronInput {
                    enabled: Some(false),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert!(!paused.enabled);
        assert!(paused.next_run_at.is_none());
        assert_eq!(paused.notify_group.as_deref(), Some("Deals"));

        let cleared = store
            .update_cron(
                &created.id,
                UpdateCronInput {
                    notify_group: Some(None),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert!(cleared.notify_group.is_none());

        let run = store.start_cron_run(&created.id, None, None).unwrap();
        store
            .finish_cron_run(
                &run.id,
                &created.id,
                "completed",
                Some(0),
                Some("All good"),
                None,
                None,
                None,
            )
            .unwrap();
        let runs = store.list_cron_runs(&created.id, 10).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].status, "completed");
        assert_eq!(runs[0].output_excerpt.as_deref(), Some("All good"));

        assert!(store.delete_cron(&created.id).unwrap());
        assert!(store.list_crons().unwrap().is_empty());
    }

    #[test]
    fn migrates_legacy_crons_table_without_notify_group() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("state.db");
        {
            let conn = rusqlite::Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE crons (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    enabled INTEGER NOT NULL DEFAULT 1,
                    schedule TEXT NOT NULL,
                    timezone TEXT NOT NULL DEFAULT 'UTC',
                    kind TEXT NOT NULL,
                    payload_json TEXT NOT NULL,
                    notify_policy TEXT NOT NULL DEFAULT 'on_error',
                    notifier_name TEXT,
                    next_run_at TEXT,
                    last_run_at TEXT,
                    last_status TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                INSERT INTO crons (
                    id, name, enabled, schedule, timezone, kind, payload_json,
                    notify_policy, notifier_name, next_run_at, last_run_at, last_status,
                    created_at, updated_at
                ) VALUES (
                    'legacy-1', 'Legacy', 1, '0 8 * * *', 'UTC', 'script',
                    '{\"kind\":\"script\",\"command\":\"echo hi\",\"cwd\":null}',
                    'on_error', NULL, NULL, NULL, NULL,
                    '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'
                );",
            )
            .unwrap();
        }

        let store = ProfileStore::open(&db_path).unwrap();
        let cron = store.get_cron("legacy-1").unwrap().unwrap();
        assert_eq!(cron.name, "Legacy");
        assert!(cron.notify_group.is_none());
        assert!(!cron.hide_from_sessions);
    }

    #[test]
    fn hide_from_sessions_filters_cron_sessions_from_history() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();

        let cron = store
            .create_cron(CreateCronInput {
                name: "Silent".to_string(),
                enabled: true,
                schedule: "0 8 * * *".to_string(),
                timezone: "UTC".to_string(),
                payload: CronPayload::Script {
                    command: "echo hi".to_string(),
                    cwd: None,
                },
                notify_policy: CronNotifyPolicy::default(),
                notifier_name: None,
                notify_group: None,
                hide_from_sessions: true,
            })
            .unwrap();
        assert!(cron.hide_from_sessions);

        let hidden = store
            .create_session_for_cron("[Cron] Silent", &cron.id, None)
            .unwrap();
        let chat = store.create_session("Chat", "chat").unwrap();

        let listed = store.list_sessions(20, true).unwrap();
        let ids: Vec<&str> = listed.iter().map(|s| s.id.as_str()).collect();
        assert!(ids.contains(&chat.id.as_str()));
        assert!(!ids.contains(&hidden.id.as_str()));

        let updated = store
            .update_cron(
                &cron.id,
                UpdateCronInput {
                    hide_from_sessions: Some(false),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert!(!updated.hide_from_sessions);
        let listed = store.list_sessions(20, true).unwrap();
        assert!(listed.iter().any(|s| s.id == hidden.id));
    }

    #[test]
    fn legacy_code_cron_payload_ignores_removed_no_cleanup_field() {
        let payload: CronPayload = serde_json::from_str(
            r#"{"kind":"code","dry_run":true,"no_cleanup":true,"max_per_run":4}"#,
        )
        .unwrap();
        assert_eq!(
            payload,
            CronPayload::Code {
                dry_run: true,
                max_per_run: Some(4),
            }
        );
    }
}
