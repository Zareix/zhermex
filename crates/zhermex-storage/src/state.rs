use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
use zhermex_core::config::RetentionConfig;
use zhermex_core::events::{RunEventKind, SessionEvent};
use zhermex_core::traits::{ChatMessage, ContentPart, MessageRole, TokenUsage};
use zhermex_core::{Result, ZhermexError};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SessionRecord {
    pub id: String,
    pub title: String,
    pub source: String,
    pub cron_id: Option<String>,
    pub model_override: Option<String>,
    pub archived: bool,
    pub summary: Option<String>,
    pub summary_through_message_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// Profile owning the session. Never stored in the per-profile state.db;
    /// set by the API layer when listing sessions across profiles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_slug: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MessageRecord {
    pub id: String,
    pub session_id: String,
    pub run_id: Option<String>,
    pub role: MessageRole,
    pub parts: Vec<ContentPart>,
    pub usage: Option<TokenUsage>,
    pub created_at: String,
}

impl MessageRecord {
    pub fn to_chat_message(&self) -> ChatMessage {
        ChatMessage {
            role: self.role.clone(),
            parts: self.parts.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RunRecord {
    pub id: String,
    pub session_id: String,
    pub status: String,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub error: Option<String>,
    pub last_seq: i64,
    pub model_used: Option<String>,
    pub usage: Option<TokenUsage>,
    #[serde(default)]
    pub ttft_ms: Option<i64>,
    #[serde(default)]
    pub turns_count: i64,
    /// Wall-clock duration of the turn in milliseconds. Persisted by the server
    /// for new runs; derived from `finished_at - started_at` for older runs.
    #[serde(default)]
    pub duration_ms: Option<i64>,
    /// Sequence of the run's first persisted event (0 for legacy runs), so a
    /// client can replay only this run with `after_seq = start_seq - 1`.
    #[serde(default)]
    pub start_seq: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct QueuedMessageRecord {
    pub id: String,
    pub session_id: String,
    pub position: i64,
    pub parts: Vec<ContentPart>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SessionCompactionRecord {
    pub id: String,
    pub session_id: String,
    /// Last message present in the session at the moment compaction ran
    /// (visual checkpoint anchor in the thread).
    pub after_message_id: String,
    /// Last message folded into the summary (`sessions.summary_through_message_id`).
    pub through_message_id: String,
    pub compacted_messages: usize,
    pub summary_chars: usize,
    /// `"auto"` or `"manual"`.
    pub mode: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SessionSearchHit {
    pub session_id: String,
    pub message_id: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AttachmentRecord {
    pub id: String,
    pub session_id: Option<String>,
    pub message_id: Option<String>,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: u64,
    /// File name inside the profile's `uploads/` directory.
    pub storage_name: String,
    pub sha256: String,
    pub created_at: String,
}

/// Row counts and SQLite page/freelist metrics for a profile `state.db`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProfileStorageStats {
    pub sessions_count: i64,
    pub messages_count: i64,
    pub runs_count: i64,
    pub run_events_count: i64,
    pub tool_executions_count: i64,
    pub page_size: u64,
    pub page_count: u64,
    pub freelist_pages: u64,
    pub free_bytes: u64,
    /// SQLite `PRAGMA auto_vacuum` mode (`0` = NONE, `1` = FULL, `2` = INCREMENTAL).
    pub auto_vacuum: i64,
}

/// Summary of rows/files matched by a retention preview or deleted by a retention pass.
#[derive(Debug, Clone, Default)]
pub struct RetentionOutcome {
    pub archived_sessions: usize,
    pub inactive_sessions: usize,
    pub sessions_deleted: usize,
    pub messages_deleted: usize,
    pub run_events_deleted: usize,
    pub attachment_files: Vec<String>,
}

impl RetentionOutcome {
    pub fn is_empty(&self) -> bool {
        self.sessions_deleted == 0 && self.run_events_deleted == 0
    }
}

/// Result of a `VACUUM` / `PRAGMA incremental_vacuum` pass.
#[derive(Debug, Clone, Copy, Default)]
pub struct VacuumOutcome {
    pub ran: bool,
    pub mode: &'static str,
    pub pages_freed: u64,
    pub freed_bytes: u64,
    pub duration_ms: u64,
}

#[derive(Clone)]
pub struct ProfileStore {
    pub(crate) conn: Arc<Mutex<Connection>>,
}

impl ProfileStore {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with_options(path, true)
    }

    pub fn open_with_options(path: &Path, auto_vacuum_migrate: bool) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)
            .map_err(|e| ZhermexError::Storage(format!("failed to open state.db: {e}")))?;

        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        // Must run before any table/WAL page is written on brand-new databases so
        // `auto_vacuum = INCREMENTAL` takes effect without a one-shot VACUUM.
        let initial_pages: i64 = conn
            .pragma_query_value(None, "page_count", |r| r.get(0))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        if initial_pages == 0 {
            conn.pragma_update(None, "auto_vacuum", "INCREMENTAL")
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        }

        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        conn.pragma_update(None, "cache_size", -16384_i64)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        conn.pragma_update(None, "temp_store", "MEMORY")
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        conn.pragma_update(None, "mmap_size", 67_108_864_i64)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        let profile_slug = path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("");
        store.migrate()?;
        if auto_vacuum_migrate {
            store.ensure_incremental_auto_vacuum(profile_slug)?;
        }
        store.mark_orphaned_runs_failed(profile_slug)?;
        Ok(store)
    }

    /// One-shot migration for legacy databases created with `auto_vacuum = NONE`:
    /// switching to `INCREMENTAL` requires a single `VACUUM` rewrite.
    fn ensure_incremental_auto_vacuum(&self, profile_slug: &str) -> Result<()> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mode: i64 = conn
            .pragma_query_value(None, "auto_vacuum", |r| r.get(0))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        if mode == 2 {
            return Ok(());
        }
        let page_size: u64 = conn
            .pragma_query_value(None, "page_size", |r| r.get::<_, i64>(0))
            .map(|v| v.max(0) as u64)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let before_pages: u64 = conn
            .pragma_query_value(None, "page_count", |r| r.get::<_, i64>(0))
            .map(|v| v.max(0) as u64)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let started = Instant::now();
        conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL; VACUUM;")
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let duration_ms = started.elapsed().as_millis() as u64;

        let after_pages: u64 = conn
            .pragma_query_value(None, "page_count", |r| r.get::<_, i64>(0))
            .map(|v| v.max(0) as u64)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let pages_freed = before_pages.saturating_sub(after_pages);
        let freed_bytes = pages_freed.saturating_mul(page_size);
        tracing::info!(
            event = "storage.vacuum.completed",
            profile = %profile_slug,
            mode = "auto_vacuum_migrate",
            pages_freed,
            freed_bytes,
            duration_ms,
            "storage.vacuum.completed"
        );
        Ok(())
    }

    fn migrate(&self) -> Result<()> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                source TEXT NOT NULL DEFAULT 'chat',
                cron_id TEXT,
                model_override TEXT,
                archived INTEGER NOT NULL DEFAULT 0,
                summary TEXT,
                summary_through_message_id TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_sessions_updated ON sessions(updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_sessions_active_list
                ON sessions(archived, source, updated_at DESC);

            CREATE TABLE IF NOT EXISTS runs (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                status TEXT NOT NULL,
                started_at TEXT NOT NULL,
                finished_at TEXT,
                error TEXT,
                last_seq INTEGER NOT NULL DEFAULT 0,
                model_used TEXT,
                usage_json TEXT,
                ttft_ms INTEGER,
                turns_count INTEGER NOT NULL DEFAULT 0,
                duration_ms INTEGER,
                start_seq INTEGER NOT NULL DEFAULT 0
            );

            CREATE INDEX IF NOT EXISTS idx_runs_session ON runs(session_id, started_at DESC);
            CREATE INDEX IF NOT EXISTS idx_runs_started ON runs(started_at DESC);

            CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
                role TEXT NOT NULL,
                content_json TEXT NOT NULL,
                plain_text TEXT NOT NULL DEFAULT '',
                token_usage_json TEXT,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_messages_session ON messages(session_id, created_at ASC);
            CREATE INDEX IF NOT EXISTS idx_messages_run ON messages(run_id);

            CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
                id UNINDEXED,
                session_id UNINDEXED,
                plain_text,
                content='messages',
                content_rowid='rowid'
            );

            CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
                INSERT INTO messages_fts(rowid, id, session_id, plain_text)
                VALUES (new.rowid, new.id, new.session_id, new.plain_text);
            END;

            CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
                INSERT INTO messages_fts(messages_fts, rowid, id, session_id, plain_text)
                VALUES ('delete', old.rowid, old.id, old.session_id, old.plain_text);
            END;

            CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE ON messages BEGIN
                INSERT INTO messages_fts(messages_fts, rowid, id, session_id, plain_text)
                VALUES ('delete', old.rowid, old.id, old.session_id, old.plain_text);
                INSERT INTO messages_fts(rowid, id, session_id, plain_text)
                VALUES (new.rowid, new.id, new.session_id, new.plain_text);
            END;

            CREATE TABLE IF NOT EXISTS run_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                seq INTEGER NOT NULL,
                event_type TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE UNIQUE INDEX IF NOT EXISTS idx_run_events_session_seq
                ON run_events(session_id, seq);
            CREATE INDEX IF NOT EXISTS idx_run_events_run_type
                ON run_events(run_id, event_type);

            CREATE TABLE IF NOT EXISTS crons (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                schedule TEXT NOT NULL,
                timezone TEXT NOT NULL DEFAULT 'UTC',
                kind TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                notify_policy TEXT NOT NULL DEFAULT 'on_error',
                notifier_name TEXT,
                notify_group TEXT,
                hide_from_sessions INTEGER NOT NULL DEFAULT 0,
                next_run_at TEXT,
                last_run_at TEXT,
                last_status TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_crons_due ON crons(enabled, next_run_at) WHERE enabled = 1;

            CREATE TABLE IF NOT EXISTS cron_runs (
                id TEXT PRIMARY KEY,
                cron_id TEXT NOT NULL REFERENCES crons(id) ON DELETE CASCADE,
                run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
                session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL,
                status TEXT NOT NULL,
                exit_code INTEGER,
                output_excerpt TEXT,
                started_at TEXT NOT NULL,
                finished_at TEXT
            );

            CREATE INDEX IF NOT EXISTS idx_cron_runs_cron ON cron_runs(cron_id, started_at DESC);
            CREATE INDEX IF NOT EXISTS idx_cron_runs_session ON cron_runs(session_id);
            CREATE INDEX IF NOT EXISTS idx_cron_runs_run ON cron_runs(run_id);

            CREATE TABLE IF NOT EXISTS tool_executions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                tool_call_id TEXT NOT NULL,
                tool_name TEXT NOT NULL,
                mcp_server TEXT,
                duration_ms INTEGER NOT NULL,
                is_error INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_tool_executions_created
                ON tool_executions(created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_tool_executions_name
                ON tool_executions(tool_name);
            CREATE INDEX IF NOT EXISTS idx_tool_executions_session
                ON tool_executions(session_id);
            CREATE INDEX IF NOT EXISTS idx_tool_executions_run
                ON tool_executions(run_id);

            CREATE TABLE IF NOT EXISTS session_compactions (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                after_message_id TEXT NOT NULL,
                through_message_id TEXT NOT NULL,
                compacted_messages INTEGER NOT NULL,
                summary_chars INTEGER NOT NULL,
                mode TEXT NOT NULL DEFAULT 'auto',
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_session_compactions_session
                ON session_compactions(session_id, created_at ASC);

            CREATE TABLE IF NOT EXISTS queued_messages (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                position INTEGER NOT NULL,
                parts_json TEXT NOT NULL,
                skills_json TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_queued_messages_session
                ON queued_messages(session_id, position ASC);

            CREATE TABLE IF NOT EXISTS attachments (
                id TEXT PRIMARY KEY,
                session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL,
                message_id TEXT REFERENCES messages(id) ON DELETE SET NULL,
                filename TEXT NOT NULL,
                mime_type TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                storage_name TEXT NOT NULL,
                sha256 TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_attachments_session ON attachments(session_id);
            CREATE INDEX IF NOT EXISTS idx_attachments_message ON attachments(message_id);

            CREATE INDEX IF NOT EXISTS idx_attachments_orphan
                ON attachments(created_at) WHERE message_id IS NULL;

            CREATE TABLE IF NOT EXISTS secrets (
                name TEXT PRIMARY KEY,
                description TEXT,
                nonce BLOB NOT NULL,
                ciphertext BLOB NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS content_revisions (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                target TEXT NOT NULL,
                action TEXT NOT NULL,
                actor TEXT NOT NULL,
                source TEXT NOT NULL,
                session_id TEXT,
                run_id TEXT,
                snapshot_json TEXT NOT NULL,
                size_bytes INTEGER NOT NULL DEFAULT 0,
                files_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_content_revisions_target
                ON content_revisions(kind, target, created_at DESC, id DESC);

            CREATE TABLE IF NOT EXISTS code_issue_launches (
                id TEXT PRIMARY KEY,
                repo TEXT NOT NULL,
                issue_number INTEGER NOT NULL,
                issue_title TEXT NOT NULL,
                issue_url TEXT NOT NULL,
                status TEXT NOT NULL,
                tier TEXT NOT NULL,
                model TEXT NOT NULL,
                t3_project TEXT NOT NULL,
                environment_id TEXT,
                thread_id TEXT,
                error TEXT,
                launched_at TEXT NOT NULL,
                last_human_comment_at TEXT,
                launch_count INTEGER NOT NULL DEFAULT 1,
                updated_at TEXT NOT NULL,
                UNIQUE(repo, issue_number)
            );

            CREATE INDEX IF NOT EXISTS idx_code_issue_launches_repo
                ON code_issue_launches(repo, issue_number);

            CREATE TABLE IF NOT EXISTS code_thread_launches (
                id TEXT PRIMARY KEY,
                repo TEXT NOT NULL,
                t3_project TEXT NOT NULL,
                title TEXT NOT NULL,
                prompt TEXT NOT NULL,
                status TEXT NOT NULL,
                tier TEXT NOT NULL,
                model TEXT NOT NULL,
                base_ref TEXT NOT NULL,
                environment_id TEXT,
                thread_id TEXT,
                error TEXT,
                launched_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_code_thread_launches_repo
                ON code_thread_launches(repo, launched_at DESC);
            "#,
        )
        .map_err(|e| ZhermexError::Storage(format!("state.db migration failed: {e}")))?;

        // Idempotent column migrations for existing state.db instances.
        let ensure_column = |table: &str, column: &str, alter_sql: &str| -> Result<()> {
            let mut stmt = conn
                .prepare(&format!("PRAGMA table_info({table})"))
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            let cols: Vec<String> = stmt
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|e| ZhermexError::Storage(e.to_string()))?
                .filter_map(std::result::Result::ok)
                .collect();
            drop(stmt);
            if !cols.iter().any(|c| c == column) {
                conn.execute(alter_sql, [])
                    .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            }
            Ok(())
        };

        ensure_column(
            "sessions",
            "summary_through_message_id",
            "ALTER TABLE sessions ADD COLUMN summary_through_message_id TEXT",
        )?;
        ensure_column(
            "runs",
            "ttft_ms",
            "ALTER TABLE runs ADD COLUMN ttft_ms INTEGER",
        )?;
        ensure_column(
            "runs",
            "turns_count",
            "ALTER TABLE runs ADD COLUMN turns_count INTEGER NOT NULL DEFAULT 0",
        )?;
        ensure_column(
            "runs",
            "duration_ms",
            "ALTER TABLE runs ADD COLUMN duration_ms INTEGER",
        )?;
        ensure_column(
            "runs",
            "start_seq",
            "ALTER TABLE runs ADD COLUMN start_seq INTEGER NOT NULL DEFAULT 0",
        )?;
        ensure_column(
            "crons",
            "notify_group",
            "ALTER TABLE crons ADD COLUMN notify_group TEXT",
        )?;
        ensure_column(
            "crons",
            "hide_from_sessions",
            "ALTER TABLE crons ADD COLUMN hide_from_sessions INTEGER NOT NULL DEFAULT 0",
        )?;
        ensure_column(
            "queued_messages",
            "skills_json",
            "ALTER TABLE queued_messages ADD COLUMN skills_json TEXT NOT NULL DEFAULT '[]'",
        )?;
        Ok(())
    }

    /// Marks stale `running`/`queued` runs from an unclean shutdown as `failed`.
    fn mark_orphaned_runs_failed(&self, profile_slug: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let recovered_runs = conn
            .execute(
                "UPDATE runs
                 SET status = 'failed', finished_at = ?1, error = 'server restarted while run was active'
                 WHERE status IN ('running', 'queued')",
                params![now],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        if recovered_runs > 0 {
            tracing::warn!(
                event = "run.failed",
                request_id = "",
                run_id = "",
                session_id = "",
                profile = %profile_slug,
                user_id = "",
                source = "startup",
                model = "",
                error_class = "orphaned_startup_recovery",
                turns = 0u64,
                duration_ms = 0u64,
                recovered_runs,
                error = "server restarted while run was active",
                "run.failed"
            );
        }
        let recovered_crons = conn
            .execute(
                "UPDATE cron_runs
                 SET status = 'failed', finished_at = ?1, output_excerpt = COALESCE(output_excerpt, 'server restarted while cron run was active')
                 WHERE status = 'running'",
                params![now],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        if recovered_crons > 0 {
            tracing::warn!(
                event = "cron.failed",
                request_id = "",
                profile = %profile_slug,
                user_id = "",
                source = "startup",
                cron_id = "",
                cron_name = "",
                kind = "",
                error_class = "orphaned_startup_recovery",
                duration_ms = 0u64,
                exit_code = -1i32,
                recovered_runs = recovered_crons,
                error = "server restarted while cron run was active",
                "cron.failed"
            );
        }
        Ok(())
    }

    pub fn create_session(&self, title: &str, source: &str) -> Result<SessionRecord> {
        let id = Uuid::now_v7().to_string();
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "INSERT INTO sessions (id, title, source, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            params![id, title, source, now],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(SessionRecord {
            id,
            title: title.to_string(),
            source: source.to_string(),
            cron_id: None,
            model_override: None,
            archived: false,
            summary: None,
            summary_through_message_id: None,
            created_at: now.clone(),
            updated_at: now,
            profile_slug: None,
        })
    }

    pub fn get_session(&self, session_id: &str) -> Result<Option<SessionRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.query_row(
            "SELECT id, title, source, cron_id, model_override, archived, summary, summary_through_message_id, created_at, updated_at
             FROM sessions WHERE id = ?1",
            params![session_id],
            map_session_row,
        )
        .optional()
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    pub fn list_sessions(&self, limit: i64, include_crons: bool) -> Result<Vec<SessionRecord>> {
        self.list_sessions_filtered(limit, include_crons, false)
    }

    pub fn list_sessions_filtered(
        &self,
        limit: i64,
        include_crons: bool,
        include_archived: bool,
    ) -> Result<Vec<SessionRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let sql = match (include_crons, include_archived) {
            (true, true) => {
                "SELECT id, title, source, cron_id, model_override, archived, summary, summary_through_message_id, created_at, updated_at
                 FROM sessions
                 WHERE NOT (source = 'cron' AND cron_id IN (SELECT id FROM crons WHERE hide_from_sessions = 1))
                 ORDER BY updated_at DESC
                 LIMIT ?1"
            }
            (true, false) => {
                "SELECT id, title, source, cron_id, model_override, archived, summary, summary_through_message_id, created_at, updated_at
                 FROM sessions
                 WHERE archived = 0
                   AND NOT (source = 'cron' AND cron_id IN (SELECT id FROM crons WHERE hide_from_sessions = 1))
                 ORDER BY updated_at DESC
                 LIMIT ?1"
            }
            (false, true) => {
                "SELECT id, title, source, cron_id, model_override, archived, summary, summary_through_message_id, created_at, updated_at
                 FROM sessions
                 WHERE source != 'cron'
                 ORDER BY updated_at DESC
                 LIMIT ?1"
            }
            (false, false) => {
                "SELECT id, title, source, cron_id, model_override, archived, summary, summary_through_message_id, created_at, updated_at
                 FROM sessions
                 WHERE archived = 0 AND source != 'cron'
                 ORDER BY updated_at DESC
                 LIMIT ?1"
            }
        };
        let mut stmt = conn
            .prepare(sql)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(params![limit], map_session_row)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    /// Fetches many sessions in a single query (fixes the N+1 on FTS hits).
    pub fn get_sessions_by_ids(&self, ids: &[String]) -> Result<HashMap<String, SessionRecord>> {
        let mut out = HashMap::with_capacity(ids.len());
        if ids.is_empty() {
            return Ok(out);
        }
        let placeholders = vec!["?"; ids.len()].join(", ");
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare(&format!(
                "SELECT id, title, source, cron_id, model_override, archived, summary, summary_through_message_id, created_at, updated_at
                 FROM sessions
                 WHERE id IN ({placeholders})"
            ))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(ids), map_session_row)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        for r in rows {
            let record = r.map_err(|e| ZhermexError::Storage(e.to_string()))?;
            out.insert(record.id.clone(), record);
        }
        Ok(out)
    }

    pub fn count_messages(&self, session_id: &str) -> Result<i64> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE session_id = ?1",
            params![session_id],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    pub fn update_session(
        &self,
        session_id: &str,
        title: Option<&str>,
        archived: Option<bool>,
        model_override: Option<Option<&str>>,
    ) -> Result<Option<SessionRecord>> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("state db mutex poisoned");

        if let Some(t) = title {
            conn.execute(
                "UPDATE sessions SET title = ?1, updated_at = ?2 WHERE id = ?3",
                params![t, now, session_id],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        }
        if let Some(a) = archived {
            conn.execute(
                "UPDATE sessions SET archived = ?1, updated_at = ?2 WHERE id = ?3",
                params![i64::from(a), now, session_id],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        }
        if let Some(m) = model_override {
            conn.execute(
                "UPDATE sessions SET model_override = ?1, updated_at = ?2 WHERE id = ?3",
                params![m, now, session_id],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        }

        conn.query_row(
            "SELECT id, title, source, cron_id, model_override, archived, summary, summary_through_message_id, created_at, updated_at
             FROM sessions WHERE id = ?1",
            params![session_id],
            map_session_row,
        )
        .optional()
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    pub fn update_session_summary(
        &self,
        session_id: &str,
        summary: &str,
        through_message_id: &str,
    ) -> Result<Option<SessionRecord>> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "UPDATE sessions
             SET summary = ?1, summary_through_message_id = ?2, updated_at = ?3
             WHERE id = ?4",
            params![summary, through_message_id, now, session_id],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        conn.query_row(
            "SELECT id, title, source, cron_id, model_override, archived, summary, summary_through_message_id, created_at, updated_at
             FROM sessions WHERE id = ?1",
            params![session_id],
            map_session_row,
        )
        .optional()
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    pub fn record_session_compaction(
        &self,
        session_id: &str,
        after_message_id: &str,
        through_message_id: &str,
        compacted_messages: usize,
        summary_chars: usize,
        mode: &str,
    ) -> Result<SessionCompactionRecord> {
        let id = Uuid::now_v7().to_string();
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "INSERT INTO session_compactions (
                id, session_id, after_message_id, through_message_id,
                compacted_messages, summary_chars, mode, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                session_id,
                after_message_id,
                through_message_id,
                compacted_messages as i64,
                summary_chars as i64,
                mode,
                now,
            ],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(SessionCompactionRecord {
            id,
            session_id: session_id.to_string(),
            after_message_id: after_message_id.to_string(),
            through_message_id: through_message_id.to_string(),
            compacted_messages,
            summary_chars,
            mode: mode.to_string(),
            created_at: now,
        })
    }

    pub fn list_session_compactions(
        &self,
        session_id: &str,
    ) -> Result<Vec<SessionCompactionRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare_cached(
                "SELECT id, session_id, after_message_id, through_message_id,
                        compacted_messages, summary_chars, mode, created_at
                 FROM session_compactions
                 WHERE session_id = ?1
                 ORDER BY created_at ASC, rowid ASC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![session_id], |row| {
                let compacted: i64 = row.get(4)?;
                let summary_chars: i64 = row.get(5)?;
                Ok(SessionCompactionRecord {
                    id: row.get(0)?,
                    session_id: row.get(1)?,
                    after_message_id: row.get(2)?,
                    through_message_id: row.get(3)?,
                    compacted_messages: usize::try_from(compacted).unwrap_or(0),
                    summary_chars: usize::try_from(summary_chars).unwrap_or(0),
                    mode: row.get(6)?,
                    created_at: row.get(7)?,
                })
            })
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn delete_session(&self, session_id: &str) -> Result<bool> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let affected = conn
            .execute("DELETE FROM sessions WHERE id = ?1", params![session_id])
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(affected > 0)
    }

    pub fn insert_message(
        &self,
        session_id: &str,
        run_id: Option<&str>,
        role: MessageRole,
        parts: &[ContentPart],
        usage: Option<&TokenUsage>,
    ) -> Result<MessageRecord> {
        let id = Uuid::now_v7().to_string();
        let now = Utc::now().to_rfc3339();
        let content_json =
            serde_json::to_string(parts).map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let plain_text = extract_plain_text(parts);
        let usage_json = usage
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let role_str = role_to_str(&role);

        let mut conn = self.conn.lock().expect("state db mutex poisoned");
        let tx = conn
            .transaction()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        tx.execute(
            "INSERT INTO messages (id, session_id, run_id, role, content_json, plain_text, token_usage_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, session_id, run_id, role_str, content_json, plain_text, usage_json, now],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        tx.execute(
            "UPDATE sessions SET updated_at = ?1 WHERE id = ?2",
            params![now, session_id],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        tx.commit()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(MessageRecord {
            id,
            session_id: session_id.to_string(),
            run_id: run_id.map(str::to_string),
            role,
            parts: parts.to_vec(),
            usage: usage.cloned(),
            created_at: now,
        })
    }

    /// Inserts a message with a caller-provided id (used for steering, where the
    /// API handler must return the id before the run persists the message).
    #[allow(clippy::too_many_arguments)]
    pub fn insert_message_with_id(
        &self,
        id: &str,
        session_id: &str,
        run_id: Option<&str>,
        role: MessageRole,
        parts: &[ContentPart],
        usage: Option<&TokenUsage>,
    ) -> Result<MessageRecord> {
        let now = Utc::now().to_rfc3339();
        let content_json =
            serde_json::to_string(parts).map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let plain_text = extract_plain_text(parts);
        let usage_json = usage
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let role_str = role_to_str(&role);

        let mut conn = self.conn.lock().expect("state db mutex poisoned");
        let tx = conn
            .transaction()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        tx.execute(
            "INSERT INTO messages (id, session_id, run_id, role, content_json, plain_text, token_usage_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, session_id, run_id, role_str, content_json, plain_text, usage_json, now],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        tx.execute(
            "UPDATE sessions SET updated_at = ?1 WHERE id = ?2",
            params![now, session_id],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        tx.commit()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(MessageRecord {
            id: id.to_string(),
            session_id: session_id.to_string(),
            run_id: run_id.map(str::to_string),
            role,
            parts: parts.to_vec(),
            usage: usage.cloned(),
            created_at: now,
        })
    }

    // ---- Durable message queue (issue #17) ----

    const MAX_QUEUED_MESSAGES: i64 = 20;
    /// Cap the serialized size of a queued message so a huge attachment cannot
    /// bloat the queue table.
    const MAX_QUEUED_PARTS_JSON_BYTES: usize = 64 * 1024;

    fn map_queued_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<QueuedMessageRecord> {
        let parts_json: String = row.get(3)?;
        let skills_json: String = row.get(4)?;
        Ok(QueuedMessageRecord {
            id: row.get(0)?,
            session_id: row.get(1)?,
            position: row.get(2)?,
            parts: serde_json::from_str(&parts_json).unwrap_or_default(),
            skills: serde_json::from_str(&skills_json).unwrap_or_default(),
            created_at: row.get(5)?,
        })
    }

    /// Appends a message to the end of the session queue.
    pub fn enqueue_message(
        &self,
        session_id: &str,
        parts: &[ContentPart],
    ) -> Result<QueuedMessageRecord> {
        self.enqueue_message_with_skills(session_id, parts, &[])
    }

    /// Appends a message (with optional explicit skill slugs to preload) to the
    /// end of the session queue.
    pub fn enqueue_message_with_skills(
        &self,
        session_id: &str,
        parts: &[ContentPart],
        skills: &[String],
    ) -> Result<QueuedMessageRecord> {
        let parts_json =
            serde_json::to_string(parts).map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let skills_json =
            serde_json::to_string(skills).map_err(|e| ZhermexError::Storage(e.to_string()))?;
        if parts_json.len() > Self::MAX_QUEUED_PARTS_JSON_BYTES {
            return Err(ZhermexError::Validation(
                "queued message is too large (64 KiB of serialized content max)".to_string(),
            ));
        }
        if parts.is_empty() {
            return Err(ZhermexError::Validation(
                "message content must not be empty".to_string(),
            ));
        }

        let id = Uuid::now_v7().to_string();
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let position: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(position), -1) + 1 FROM queued_messages WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM queued_messages WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        if count >= Self::MAX_QUEUED_MESSAGES {
            return Err(ZhermexError::Validation(format!(
                "message queue is full (max {} pending messages)",
                Self::MAX_QUEUED_MESSAGES
            )));
        }
        conn.execute(
            "INSERT INTO queued_messages (id, session_id, position, parts_json, skills_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, session_id, position, parts_json, skills_json, now],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(QueuedMessageRecord {
            id,
            session_id: session_id.to_string(),
            position,
            parts: parts.to_vec(),
            skills: skills.to_vec(),
            created_at: now,
        })
    }

    /// Puts a message back at the front of the queue (used when a drain fails).
    pub fn enqueue_message_front(
        &self,
        session_id: &str,
        parts: &[ContentPart],
    ) -> Result<QueuedMessageRecord> {
        self.enqueue_message_front_with_skills(session_id, parts, &[])
    }

    /// Puts a message (with optional explicit skill slugs) back at the front of
    /// the queue when a drain fails.
    pub fn enqueue_message_front_with_skills(
        &self,
        session_id: &str,
        parts: &[ContentPart],
        skills: &[String],
    ) -> Result<QueuedMessageRecord> {
        let parts_json =
            serde_json::to_string(parts).map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let skills_json =
            serde_json::to_string(skills).map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let id = Uuid::now_v7().to_string();
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let position: i64 = conn
            .query_row(
                "SELECT COALESCE(MIN(position), 0) - 1 FROM queued_messages WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        conn.execute(
            "INSERT INTO queued_messages (id, session_id, position, parts_json, skills_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, session_id, position, parts_json, skills_json, now],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(QueuedMessageRecord {
            id,
            session_id: session_id.to_string(),
            position,
            parts: parts.to_vec(),
            skills: skills.to_vec(),
            created_at: now,
        })
    }

    pub fn list_queued_messages(&self, session_id: &str) -> Result<Vec<QueuedMessageRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT id, session_id, position, parts_json, skills_json, created_at
                 FROM queued_messages
                 WHERE session_id = ?1
                 ORDER BY position ASC, rowid ASC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![session_id], Self::map_queued_row)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    /// Atomically removes and returns the first queued message of a session.
    pub fn dequeue_first_queued(&self, session_id: &str) -> Result<Option<QueuedMessageRecord>> {
        let mut conn = self.conn.lock().expect("state db mutex poisoned");
        let tx = conn
            .transaction()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let record = tx
            .query_row(
                "SELECT id, session_id, position, parts_json, skills_json, created_at
                 FROM queued_messages
                 WHERE session_id = ?1
                 ORDER BY position ASC, rowid ASC
                 LIMIT 1",
                params![session_id],
                Self::map_queued_row,
            )
            .optional()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        if let Some(ref rec) = record {
            tx.execute("DELETE FROM queued_messages WHERE id = ?1", params![rec.id])
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        }
        tx.commit()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(record)
    }

    pub fn delete_queued_message(&self, session_id: &str, message_id: &str) -> Result<bool> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let affected = conn
            .execute(
                "DELETE FROM queued_messages WHERE id = ?1 AND session_id = ?2",
                params![message_id, session_id],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(affected > 0)
    }

    /// Moves a queued message to `target_index` (0-based) in the ordered queue.
    pub fn reorder_queued_message(
        &self,
        session_id: &str,
        message_id: &str,
        target_index: i64,
    ) -> Result<bool> {
        let mut conn = self.conn.lock().expect("state db mutex poisoned");
        let tx = conn
            .transaction()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let ids: Vec<String> = {
            let mut stmt = tx
                .prepare(
                    "SELECT id FROM queued_messages WHERE session_id = ?1
                     ORDER BY position ASC, rowid ASC",
                )
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![session_id], |row| row.get::<_, String>(0))
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(|e| ZhermexError::Storage(e.to_string()))?);
            }
            out
        };
        let Some(pos) = ids.iter().position(|id| id == message_id) else {
            return Ok(false);
        };
        let clamped = target_index.clamp(0, ids.len() as i64 - 1) as usize;
        let mut reordered = ids.clone();
        let item = reordered.remove(pos);
        reordered.insert(clamped, item);
        for (idx, id) in reordered.iter().enumerate() {
            tx.execute(
                "UPDATE queued_messages SET position = ?1 WHERE id = ?2",
                params![idx as i64, id],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        }
        tx.commit()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(true)
    }

    // ---- Chat attachments (issue #28) ----

    const ATTACHMENT_COLS: &str = "id, session_id, message_id, filename, mime_type, size_bytes, storage_name, sha256, created_at";

    fn map_attachment_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AttachmentRecord> {
        Ok(AttachmentRecord {
            id: row.get(0)?,
            session_id: row.get(1)?,
            message_id: row.get(2)?,
            filename: row.get(3)?,
            mime_type: row.get(4)?,
            size_bytes: row.get::<_, i64>(5)?.max(0) as u64,
            storage_name: row.get(6)?,
            sha256: row.get(7)?,
            created_at: row.get(8)?,
        })
    }

    /// Registers an uploaded attachment. `id` is caller-provided so the API can
    /// reference the attachment before the run that will use it exists.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_attachment(
        &self,
        id: &str,
        session_id: Option<&str>,
        filename: &str,
        mime_type: &str,
        size_bytes: u64,
        storage_name: &str,
        sha256: &str,
    ) -> Result<AttachmentRecord> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "INSERT INTO attachments (id, session_id, message_id, filename, mime_type, size_bytes, storage_name, sha256, created_at)
             VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, session_id, filename, mime_type, size_bytes as i64, storage_name, sha256, now],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(AttachmentRecord {
            id: id.to_string(),
            session_id: session_id.map(str::to_string),
            message_id: None,
            filename: filename.to_string(),
            mime_type: mime_type.to_string(),
            size_bytes,
            storage_name: storage_name.to_string(),
            sha256: sha256.to_string(),
            created_at: now,
        })
    }

    pub fn get_attachment(&self, id: &str) -> Result<Option<AttachmentRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.query_row(
            &format!(
                "SELECT {} FROM attachments WHERE id = ?1",
                Self::ATTACHMENT_COLS
            ),
            params![id],
            Self::map_attachment_row,
        )
        .optional()
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    pub fn get_attachments_by_ids(&self, ids: &[String]) -> Result<Vec<AttachmentRecord>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut out = Vec::with_capacity(ids.len());
        {
            let mut stmt = conn
                .prepare(&format!(
                    "SELECT {} FROM attachments WHERE id = ?1",
                    Self::ATTACHMENT_COLS
                ))
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            for id in ids {
                if let Some(rec) = stmt
                    .query_row(params![id], Self::map_attachment_row)
                    .optional()
                    .map_err(|e| ZhermexError::Storage(e.to_string()))?
                {
                    out.push(rec);
                }
            }
        }
        Ok(out)
    }

    /// Attaches pending uploads to a session (keeping an existing matching link).
    pub fn link_attachments_to_session(&self, ids: &[String], session_id: &str) -> Result<()> {
        let mut conn = self.conn.lock().expect("state db mutex poisoned");
        let tx = conn
            .transaction()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        for id in ids {
            tx.execute(
                "UPDATE attachments SET session_id = ?1
                 WHERE id = ?2 AND (session_id IS NULL OR session_id = ?1)",
                params![session_id, id],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        }
        tx.commit()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn link_attachments_to_message(
        &self,
        ids: &[String],
        session_id: &str,
        message_id: &str,
    ) -> Result<()> {
        let mut conn = self.conn.lock().expect("state db mutex poisoned");
        let tx = conn
            .transaction()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        for id in ids {
            tx.execute(
                "UPDATE attachments SET session_id = ?1, message_id = ?2 WHERE id = ?3",
                params![session_id, message_id, id],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        }
        tx.commit()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(())
    }

    /// Deletes an upload that was never linked to a message (e.g. the send was
    /// cancelled); refuses otherwise and returns `None`.
    pub fn delete_unattached_attachment(&self, id: &str) -> Result<Option<AttachmentRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let record = conn
            .query_row(
                &format!(
                    "SELECT {} FROM attachments WHERE id = ?1",
                    Self::ATTACHMENT_COLS
                ),
                params![id],
                Self::map_attachment_row,
            )
            .optional()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        if record.is_none() {
            return Ok(None);
        }
        let affected = conn
            .execute(
                "DELETE FROM attachments WHERE id = ?1 AND message_id IS NULL",
                params![id],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok((affected > 0).then_some(record.expect("checked above")))
    }

    pub fn list_session_attachment_storage_names(&self, session_id: &str) -> Result<Vec<String>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT storage_name FROM attachments WHERE session_id = ?1 ORDER BY created_at ASC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![session_id], |row| row.get::<_, String>(0))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    /// Deletes never-sent uploads older than `older_than_rfc3339`, returning
    /// their `storage_name`s so the caller can remove the backing files.
    pub fn prune_orphan_attachments(&self, older_than_rfc3339: &str) -> Result<Vec<String>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "DELETE FROM attachments
                 WHERE message_id IS NULL AND session_id IS NULL AND created_at < ?1
                 RETURNING storage_name",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![older_than_rfc3339], |row| row.get::<_, String>(0))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn list_messages(&self, session_id: &str) -> Result<Vec<MessageRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare_cached(
                "SELECT id, session_id, run_id, role, content_json, token_usage_json, created_at
                 FROM messages
                 WHERE session_id = ?1
                 ORDER BY created_at ASC, rowid ASC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(params![session_id], map_message_row)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    /// Lists a session's messages, optionally only those strictly after
    /// `after_message_id` (same ordering as [`Self::list_messages`]). An unknown
    /// id falls back to the full list.
    pub fn list_messages_after_id(
        &self,
        session_id: &str,
        after_message_id: Option<&str>,
    ) -> Result<Vec<MessageRecord>> {
        let Some(after_id) = after_message_id else {
            return self.list_messages(session_id);
        };
        let anchor: Option<(String, i64)> = {
            let conn = self.conn.lock().expect("state db mutex poisoned");
            conn.query_row(
                "SELECT created_at, rowid FROM messages WHERE session_id = ?1 AND id = ?2",
                params![session_id, after_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?
        };
        let Some((anchor_at, anchor_rowid)) = anchor else {
            return self.list_messages(session_id);
        };

        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare_cached(
                "SELECT id, session_id, run_id, role, content_json, token_usage_json, created_at
                 FROM messages
                 WHERE session_id = ?1
                   AND (created_at > ?2 OR (created_at = ?2 AND rowid > ?3))
                 ORDER BY created_at ASC, rowid ASC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(
                params![session_id, anchor_at, anchor_rowid],
                map_message_row,
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn create_run(&self, session_id: &str, model_used: &str) -> Result<RunRecord> {
        let id = Uuid::now_v7().to_string();
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let start_seq: i64 = conn
            .query_row(
                "SELECT MAX(
                    COALESCE((SELECT MAX(seq) FROM run_events WHERE session_id = ?1), 0),
                    COALESCE((SELECT MAX(last_seq) FROM runs WHERE session_id = ?1), 0)
                 ) + 1",
                params![session_id],
                |row| row.get(0),
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        conn.execute(
            "INSERT INTO runs (id, session_id, status, started_at, model_used, start_seq)
             VALUES (?1, ?2, 'running', ?3, ?4, ?5)",
            params![id, session_id, now, model_used, start_seq],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(RunRecord {
            id,
            session_id: session_id.to_string(),
            status: "running".to_string(),
            started_at: now,
            finished_at: None,
            error: None,
            last_seq: 0,
            model_used: Some(model_used.to_string()),
            usage: None,
            ttft_ms: None,
            turns_count: 0,
            duration_ms: None,
            start_seq,
        })
    }

    pub fn get_run(&self, run_id: &str) -> Result<Option<RunRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.query_row(
            "SELECT id, session_id, status, started_at, finished_at, error, last_seq, model_used, usage_json, ttft_ms, turns_count, duration_ms, start_seq
             FROM runs WHERE id = ?1",
            params![run_id],
            map_run_row,
        )
        .optional()
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    pub fn get_active_run_for_session(&self, session_id: &str) -> Result<Option<RunRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.query_row(
            "SELECT id, session_id, status, started_at, finished_at, error, last_seq, model_used, usage_json, ttft_ms, turns_count, duration_ms, start_seq
             FROM runs
             WHERE session_id = ?1 AND status IN ('running', 'queued')
             ORDER BY started_at DESC
             LIMIT 1",
            params![session_id],
            map_run_row,
        )
        .optional()
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    /// Lists every run of a session, oldest first (used to render per-turn durations).
    pub fn list_runs_for_session(&self, session_id: &str) -> Result<Vec<RunRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT id, session_id, status, started_at, finished_at, error, last_seq, model_used, usage_json, ttft_ms, turns_count, duration_ms, start_seq
                 FROM runs
                 WHERE session_id = ?1
                 ORDER BY started_at ASC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![session_id], map_run_row)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn finish_run(
        &self,
        run_id: &str,
        status: &str,
        error: Option<&str>,
        usage: Option<&TokenUsage>,
    ) -> Result<()> {
        self.finish_run_with_metrics(run_id, status, error, usage, None, 0, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn finish_run_with_metrics(
        &self,
        run_id: &str,
        status: &str,
        error: Option<&str>,
        usage: Option<&TokenUsage>,
        ttft_ms: Option<i64>,
        turns_count: i64,
        duration_ms: Option<i64>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let usage_json = usage
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "UPDATE runs
             SET status = ?1, finished_at = ?2, error = ?3, usage_json = ?4,
                 ttft_ms = COALESCE(?5, ttft_ms), turns_count = ?6,
                 duration_ms = COALESCE(?7, duration_ms)
             WHERE id = ?8",
            params![
                status,
                now,
                error,
                usage_json,
                ttft_ms,
                turns_count,
                duration_ms,
                run_id
            ],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_tool_execution(
        &self,
        run_id: &str,
        session_id: &str,
        tool_call_id: &str,
        tool_name: &str,
        mcp_server: Option<&str>,
        duration_ms: i64,
        is_error: bool,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "INSERT INTO tool_executions (
                run_id, session_id, tool_call_id, tool_name, mcp_server, duration_ms, is_error, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                run_id,
                session_id,
                tool_call_id,
                tool_name,
                mcp_server,
                duration_ms,
                i64::from(is_error),
                now,
            ],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn counts_summary(&self) -> Result<(i64, i64, i64)> {
        let stats = self.storage_stats()?;
        Ok((stats.sessions_count, stats.messages_count, stats.runs_count))
    }

    pub fn storage_stats(&self) -> Result<ProfileStorageStats> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let sessions_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let messages_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let runs_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM runs", [], |r| r.get(0))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let run_events_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM run_events", [], |r| r.get(0))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let tool_executions_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM tool_executions", [], |r| r.get(0))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let page_size: u64 = conn
            .pragma_query_value(None, "page_size", |r| r.get::<_, i64>(0))
            .map(|v| v.max(0) as u64)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let page_count: u64 = conn
            .pragma_query_value(None, "page_count", |r| r.get::<_, i64>(0))
            .map(|v| v.max(0) as u64)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let freelist_pages: u64 = conn
            .pragma_query_value(None, "freelist_count", |r| r.get::<_, i64>(0))
            .map(|v| v.max(0) as u64)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let auto_vacuum: i64 = conn
            .pragma_query_value(None, "auto_vacuum", |r| r.get(0))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(ProfileStorageStats {
            sessions_count,
            messages_count,
            runs_count,
            run_events_count,
            tool_executions_count,
            page_size,
            page_count,
            freelist_pages,
            free_bytes: freelist_pages.saturating_mul(page_size),
            auto_vacuum,
        })
    }

    /// Read-only dry-run of retention cutoffs (`archived_sessions_days`,
    /// `inactive_sessions_days`, `run_events_days`). Evaluates configured
    /// cutoffs regardless of `cfg.enabled` so admins can preview before enabling.
    pub fn preview_retention(
        &self,
        cfg: &RetentionConfig,
        now: DateTime<Utc>,
    ) -> Result<RetentionOutcome> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        Self::run_retention_inner(&conn, cfg, now, false)
    }

    /// Applies retention cutoffs inside a single transaction. Never touches any
    /// session with an active `running` run, nor any `run_events` of a `running`
    /// run or a run with events newer than the cutoff.
    pub fn apply_retention(
        &self,
        cfg: &RetentionConfig,
        now: DateTime<Utc>,
    ) -> Result<RetentionOutcome> {
        let mut conn = self.conn.lock().expect("state db mutex poisoned");
        let tx = conn
            .transaction()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let outcome = Self::run_retention_inner(&tx, cfg, now, true)?;
        tx.commit()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(outcome)
    }

    fn run_retention_inner(
        conn: &Connection,
        cfg: &RetentionConfig,
        now: DateTime<Utc>,
        mutate: bool,
    ) -> Result<RetentionOutcome> {
        let mut archived_ids = Vec::new();
        if let Some(days) = cfg.archived_sessions_days {
            let cutoff = (now - ChronoDuration::days(i64::from(days))).to_rfc3339();
            let mut stmt = conn
                .prepare(
                    "SELECT s.id FROM sessions s
                     WHERE s.archived = 1
                       AND s.updated_at < ?1
                       AND NOT EXISTS (
                           SELECT 1 FROM runs r
                           WHERE r.session_id = s.id AND r.status = 'running'
                       )",
                )
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![cutoff], |r| r.get::<_, String>(0))
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            for r in rows {
                archived_ids.push(r.map_err(|e| ZhermexError::Storage(e.to_string()))?);
            }
        }

        let mut inactive_ids = Vec::new();
        if let Some(days) = cfg.inactive_sessions_days {
            let cutoff = (now - ChronoDuration::days(i64::from(days))).to_rfc3339();
            let mut stmt = conn
                .prepare(
                    "SELECT s.id FROM sessions s
                     WHERE s.archived = 0
                       AND s.updated_at < ?1
                       AND NOT EXISTS (
                           SELECT 1 FROM runs r
                           WHERE r.session_id = s.id AND r.status = 'running'
                       )",
                )
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![cutoff], |r| r.get::<_, String>(0))
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            for r in rows {
                inactive_ids.push(r.map_err(|e| ZhermexError::Storage(e.to_string()))?);
            }
        }

        let session_ids: Vec<String> = archived_ids
            .iter()
            .chain(inactive_ids.iter())
            .cloned()
            .collect();
        let deleting_set: HashSet<&str> = session_ids.iter().map(String::as_str).collect();

        let mut messages_deleted: usize = 0;
        let mut run_events_deleted: usize = 0;
        let mut attachment_files = Vec::new();

        for sid in &session_ids {
            let msgs: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM messages WHERE session_id = ?1",
                    params![sid],
                    |r| r.get(0),
                )
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            messages_deleted += usize::try_from(msgs).unwrap_or(0);

            let evs: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM run_events WHERE session_id = ?1",
                    params![sid],
                    |r| r.get(0),
                )
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            run_events_deleted += usize::try_from(evs).unwrap_or(0);

            let mut att_stmt = conn
                .prepare("SELECT storage_name FROM attachments WHERE session_id = ?1")
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            let att_rows = att_stmt
                .query_map(params![sid], |r| r.get::<_, String>(0))
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            for r in att_rows {
                attachment_files.push(r.map_err(|e| ZhermexError::Storage(e.to_string()))?);
            }

            if mutate {
                conn.execute("DELETE FROM sessions WHERE id = ?1", params![sid])
                    .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            }
        }

        if let Some(days) = cfg.run_events_days {
            let cutoff = (now - ChronoDuration::days(i64::from(days))).to_rfc3339();
            if mutate {
                let removed = conn
                    .execute(
                        "DELETE FROM run_events
                         WHERE run_id IN (
                             SELECT r.id FROM runs r
                             WHERE r.status != 'running'
                               AND COALESCE(r.finished_at, r.started_at) < ?1
                               AND NOT EXISTS (
                                   SELECT 1 FROM run_events re
                                   WHERE re.run_id = r.id AND re.created_at >= ?1
                               )
                         )",
                        params![cutoff],
                    )
                    .map_err(|e| ZhermexError::Storage(e.to_string()))?;
                run_events_deleted += removed;
            } else {
                let mut stmt = conn
                    .prepare(
                        "SELECT re.session_id FROM run_events re
                         WHERE re.run_id IN (
                             SELECT r.id FROM runs r
                             WHERE r.status != 'running'
                               AND COALESCE(r.finished_at, r.started_at) < ?1
                               AND NOT EXISTS (
                                   SELECT 1 FROM run_events re2
                                   WHERE re2.run_id = r.id AND re2.created_at >= ?1
                               )
                         )",
                    )
                    .map_err(|e| ZhermexError::Storage(e.to_string()))?;
                let rows = stmt
                    .query_map(params![cutoff], |r| r.get::<_, String>(0))
                    .map_err(|e| ZhermexError::Storage(e.to_string()))?;
                for r in rows {
                    let sid = r.map_err(|e| ZhermexError::Storage(e.to_string()))?;
                    if !deleting_set.contains(sid.as_str()) {
                        run_events_deleted += 1;
                    }
                }
            }
        }

        Ok(RetentionOutcome {
            archived_sessions: archived_ids.len(),
            inactive_sessions: inactive_ids.len(),
            sessions_deleted: session_ids.len(),
            messages_deleted,
            run_events_deleted,
            attachment_files,
        })
    }

    /// Reclaims free SQLite pages back to the filesystem. Uses
    /// `PRAGMA incremental_vacuum` when `auto_vacuum = INCREMENTAL` (unless
    /// `force_full` is set), falling back to a full `VACUUM`.
    pub fn vacuum_free_pages(
        &self,
        min_freelist_pages: u64,
        force_full: bool,
    ) -> Result<VacuumOutcome> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let page_size: u64 = conn
            .pragma_query_value(None, "page_size", |r| r.get::<_, i64>(0))
            .map(|v| v.max(0) as u64)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let before_pages: u64 = conn
            .pragma_query_value(None, "page_count", |r| r.get::<_, i64>(0))
            .map(|v| v.max(0) as u64)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let freelist_pages: u64 = conn
            .pragma_query_value(None, "freelist_count", |r| r.get::<_, i64>(0))
            .map(|v| v.max(0) as u64)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let auto_vacuum: i64 = conn
            .pragma_query_value(None, "auto_vacuum", |r| r.get(0))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        if !force_full && freelist_pages < min_freelist_pages {
            return Ok(VacuumOutcome {
                ran: false,
                mode: "skipped",
                pages_freed: 0,
                freed_bytes: 0,
                duration_ms: 0,
            });
        }

        let mode = if auto_vacuum == 2 && !force_full {
            "incremental"
        } else {
            "full"
        };
        let started = Instant::now();
        if mode == "incremental" {
            conn.execute_batch("PRAGMA incremental_vacuum;")
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        } else {
            conn.execute_batch("VACUUM;")
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        }
        let duration_ms = started.elapsed().as_millis() as u64;

        let after_pages: u64 = conn
            .pragma_query_value(None, "page_count", |r| r.get::<_, i64>(0))
            .map(|v| v.max(0) as u64)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let pages_freed = before_pages.saturating_sub(after_pages);
        Ok(VacuumOutcome {
            ran: true,
            mode,
            pages_freed,
            freed_bytes: pages_freed.saturating_mul(page_size),
            duration_ms,
        })
    }

    /// Atomically allocates the next `seq` for a session, persists the event, and returns it.
    pub fn append_session_event(
        &self,
        run_id: &str,
        session_id: &str,
        kind: RunEventKind,
    ) -> Result<SessionEvent> {
        let now = Utc::now().to_rfc3339();
        let event_type = kind.event_type();
        let payload_json =
            serde_json::to_string(&kind).map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let mut conn = self.conn.lock().expect("state db mutex poisoned");
        let tx = conn
            .transaction()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let next_seq: i64 = {
            let mut stmt = tx
                .prepare_cached(
                    "SELECT MAX(
                        COALESCE((SELECT MAX(seq) FROM run_events WHERE session_id = ?1), 0),
                        COALESCE((SELECT MAX(last_seq) FROM runs WHERE session_id = ?1), 0)
                     ) + 1",
                )
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            stmt.query_row(params![session_id], |row| row.get(0))
                .map_err(|e| ZhermexError::Storage(e.to_string()))?
        };

        tx.execute(
            "INSERT INTO run_events (run_id, session_id, seq, event_type, payload_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![run_id, session_id, next_seq, event_type, payload_json, now],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        tx.execute(
            "UPDATE runs SET last_seq = ?1 WHERE id = ?2",
            params![next_seq, run_id],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        tx.commit()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(SessionEvent {
            seq: next_seq,
            run_id: run_id.to_string(),
            session_id: session_id.to_string(),
            timestamp: now,
            kind,
        })
    }

    pub fn list_events_after(&self, session_id: &str, after_seq: i64) -> Result<Vec<SessionEvent>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare_cached(
                "SELECT seq, run_id, session_id, payload_json, created_at
                 FROM run_events
                 WHERE session_id = ?1 AND seq > ?2
                 ORDER BY seq ASC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(params![session_id, after_seq], |row| {
                let payload_json: String = row.get(3)?;
                let kind: RunEventKind =
                    serde_json::from_str(&payload_json).unwrap_or(RunEventKind::RunFailed {
                        error: "corrupted event payload".to_string(),
                    });
                Ok(SessionEvent {
                    seq: row.get(0)?,
                    run_id: row.get(1)?,
                    session_id: row.get(2)?,
                    timestamp: row.get(4)?,
                    kind,
                })
            })
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn latest_session_seq(&self, session_id: &str) -> Result<i64> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.query_row(
            "SELECT MAX(
                COALESCE((SELECT MAX(seq) FROM run_events WHERE session_id = ?1), 0),
                COALESCE((SELECT MAX(last_seq) FROM runs WHERE session_id = ?1), 0)
             )",
            params![session_id],
            |row| row.get(0),
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    /// Deletes a finished run's streaming deltas and tool output chunks up to its
    /// last committed message. Deltas are only useful live (the message holds the
    /// full text); structural events are kept for replay and cursor consistency.
    pub fn prune_run_deltas(&self, session_id: &str, run_id: &str) -> Result<usize> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let bound: Option<i64> = conn
            .query_row(
                "SELECT MAX(seq) FROM run_events
                 WHERE run_id = ?1 AND event_type = 'message_committed'",
                params![run_id],
                |row| row.get(0),
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let Some(bound) = bound else {
            return Ok(0);
        };
        conn.execute(
            "DELETE FROM run_events
             WHERE session_id = ?1 AND run_id = ?2 AND seq <= ?3
               AND event_type IN ('text_delta', 'thinking_delta', 'tool_output')",
            params![session_id, run_id, bound],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    /// Flushes the WAL back into the main database (bounded, non-blocking) and
    /// refreshes the query planner statistics.
    pub fn checkpoint_wal_passive(&self) -> Result<()> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE); PRAGMA optimize;")
            .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    pub fn search_messages_fts(&self, query: &str, limit: i64) -> Result<Vec<SessionSearchHit>> {
        // FTS5 MATCH rejects raw user input ("hello (", "-foo", "foo:bar"...).
        // Search each whitespace token as a quoted phrase so operators and
        // punctuation are treated literally.
        let sanitized = query
            .split_whitespace()
            .map(|token| format!("\"{}\"", token.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" ");
        let effective = if sanitized.is_empty() {
            query
        } else {
            &sanitized
        };
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT session_id, id, snippet(messages_fts, 2, '[', ']', '...', 16)
                 FROM messages_fts
                 WHERE messages_fts MATCH ?1
                   AND session_id NOT IN (
                       SELECT id FROM sessions
                       WHERE source = 'cron'
                         AND cron_id IN (SELECT id FROM crons WHERE hide_from_sessions = 1)
                   )
                 ORDER BY rank
                 LIMIT ?2",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(params![effective, limit], |row| {
                Ok(SessionSearchHit {
                    session_id: row.get(0)?,
                    message_id: row.get(1)?,
                    snippet: row.get(2)?,
                })
            })
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let mut hits = Vec::new();
        for row in rows {
            hits.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(hits)
    }
}

fn map_message_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageRecord> {
    let role_str: String = row.get(3)?;
    let content_json: String = row.get(4)?;
    let usage_json: Option<String> = row.get(5)?;
    let parts: Vec<ContentPart> = serde_json::from_str(&content_json).unwrap_or_default();
    let usage: Option<TokenUsage> = usage_json.and_then(|s| serde_json::from_str(&s).ok());
    Ok(MessageRecord {
        id: row.get(0)?,
        session_id: row.get(1)?,
        run_id: row.get(2)?,
        role: str_to_role(&role_str),
        parts,
        usage,
        created_at: row.get(6)?,
    })
}

fn map_session_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRecord> {
    let archived_int: i64 = row.get(5)?;
    Ok(SessionRecord {
        id: row.get(0)?,
        title: row.get(1)?,
        source: row.get(2)?,
        cron_id: row.get(3)?,
        model_override: row.get(4)?,
        archived: archived_int != 0,
        summary: row.get(6)?,
        summary_through_message_id: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
        profile_slug: None,
    })
}

fn map_run_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RunRecord> {
    let usage_json: Option<String> = row.get(8)?;
    let usage = usage_json.and_then(|s| serde_json::from_str(&s).ok());
    let started_at: String = row.get(3)?;
    let finished_at: Option<String> = row.get(4)?;
    let stored_duration: Option<i64> = row.get(11)?;
    let duration_ms =
        stored_duration.or_else(|| derive_duration_ms(&started_at, finished_at.as_deref()));
    Ok(RunRecord {
        id: row.get(0)?,
        session_id: row.get(1)?,
        status: row.get(2)?,
        started_at,
        finished_at,
        error: row.get(5)?,
        last_seq: row.get(6)?,
        model_used: row.get(7)?,
        usage,
        ttft_ms: row.get(9)?,
        turns_count: row.get(10)?,
        duration_ms,
        start_seq: row.get(12)?,
    })
}

/// Fallback for runs persisted before `runs.duration_ms` existed.
fn derive_duration_ms(started_at: &str, finished_at: Option<&str>) -> Option<i64> {
    let start = chrono::DateTime::parse_from_rfc3339(started_at).ok()?;
    let end = chrono::DateTime::parse_from_rfc3339(finished_at?).ok()?;
    let ms = (end - start).num_milliseconds();
    (ms >= 0).then_some(ms)
}

fn role_to_str(role: &MessageRole) -> &'static str {
    match role {
        MessageRole::System => "system",
        MessageRole::User => "user",
        MessageRole::Assistant => "assistant",
        MessageRole::Tool => "tool",
    }
}

fn str_to_role(s: &str) -> MessageRole {
    match s {
        "system" => MessageRole::System,
        "user" => MessageRole::User,
        "tool" => MessageRole::Tool,
        _ => MessageRole::Assistant,
    }
}

fn extract_plain_text(parts: &[ContentPart]) -> String {
    let mut out = Vec::new();
    for p in parts {
        match p {
            ContentPart::Text { text } => out.push(text.as_str()),
            ContentPart::ToolResult { content, .. } => out.push(content.as_str()),
            ContentPart::Attachment { filename, .. } => out.push(filename.as_str()),
            ContentPart::EmbedUrl { url } => out.push(url.as_str()),
            ContentPart::Thinking { .. }
            | ContentPart::ImageUrl { .. }
            | ContentPart::ToolCall { .. } => {}
        }
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn state_db_migrations_fts5_and_event_replay() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();

        let session = store.create_session("NixOS setup", "chat").unwrap();
        store
            .insert_message(
                &session.id,
                None,
                MessageRole::User,
                &[ContentPart::Text {
                    text: "Configure Bark notifications with Zhermex".to_string(),
                }],
                None,
            )
            .unwrap();

        let hits = store.search_messages_fts("Bark", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].session_id, session.id);
        assert!(hits[0].snippet.contains("Bark"));

        let run = store.create_run(&session.id, "test-model").unwrap();
        let e1 = store
            .append_session_event(
                &run.id,
                &session.id,
                RunEventKind::RunStarted {
                    model: "test-model".to_string(),
                },
            )
            .unwrap();
        let e2 = store
            .append_session_event(
                &run.id,
                &session.id,
                RunEventKind::TextDelta {
                    delta: "Hello ".to_string(),
                },
            )
            .unwrap();
        assert_eq!(e1.seq, 1);
        assert_eq!(e2.seq, 2);

        let replayed = store.list_events_after(&session.id, 1).unwrap();
        assert_eq!(replayed.len(), 1);
        assert_eq!(replayed[0].seq, 2);
        assert_eq!(store.latest_session_seq(&session.id).unwrap(), 2);
    }

    #[test]
    fn run_duration_is_persisted_and_listed_per_session() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("Timer", "chat").unwrap();

        let first = store.create_run(&session.id, "m").unwrap();
        store
            .finish_run_with_metrics(&first.id, "completed", None, None, None, 1, Some(42_000))
            .unwrap();
        let second = store.create_run(&session.id, "m").unwrap();

        let runs = store.list_runs_for_session(&session.id).unwrap();
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].id, first.id);
        assert_eq!(runs[0].duration_ms, Some(42_000));
        assert_eq!(runs[1].id, second.id);
        assert_eq!(runs[1].status, "running");
        assert_eq!(runs[1].duration_ms, None);

        // A later finish without a duration must not wipe the stored value.
        store
            .finish_run(&first.id, "completed", None, None)
            .unwrap();
        assert_eq!(
            store.get_run(&first.id).unwrap().unwrap().duration_ms,
            Some(42_000)
        );
    }

    #[test]
    fn legacy_runs_without_duration_column_migrate_and_fall_back() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("state.db");
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                r#"
                CREATE TABLE sessions (
                    id TEXT PRIMARY KEY, title TEXT NOT NULL,
                    source TEXT NOT NULL DEFAULT 'chat', cron_id TEXT, model_override TEXT,
                    archived INTEGER NOT NULL DEFAULT 0, summary TEXT,
                    created_at TEXT NOT NULL, updated_at TEXT NOT NULL
                );
                CREATE TABLE runs (
                    id TEXT PRIMARY KEY, session_id TEXT NOT NULL, status TEXT NOT NULL,
                    started_at TEXT NOT NULL, finished_at TEXT, error TEXT,
                    last_seq INTEGER NOT NULL DEFAULT 0, model_used TEXT, usage_json TEXT,
                    ttft_ms INTEGER, turns_count INTEGER NOT NULL DEFAULT 0
                );
                INSERT INTO sessions (id, title, created_at, updated_at)
                    VALUES ('s1', 'Old', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
                INSERT INTO runs (id, session_id, status, started_at, finished_at)
                    VALUES ('r1', 's1', 'completed', '2026-01-01T00:00:00Z', '2026-01-01T00:00:12.500Z');
                "#,
            )
            .unwrap();
        }

        let store = ProfileStore::open(&db_path).unwrap();
        let runs = store.list_runs_for_session("s1").unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].duration_ms, Some(12_500));
    }

    fn text_parts(text: &str) -> Vec<ContentPart> {
        vec![ContentPart::Text {
            text: text.to_string(),
        }]
    }

    #[test]
    fn queued_messages_enqueue_order_and_dequeue() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("Q", "chat").unwrap();

        let a = store
            .enqueue_message(&session.id, &text_parts("first"))
            .unwrap();
        let b = store
            .enqueue_message(&session.id, &text_parts("second"))
            .unwrap();
        assert_eq!(a.position, 0);
        assert_eq!(b.position, 1);

        let listed = store.list_queued_messages(&session.id).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, a.id);
        assert_eq!(listed[1].id, b.id);

        let drained = store.dequeue_first_queued(&session.id).unwrap().unwrap();
        assert_eq!(drained.id, a.id);
        assert!(store.dequeue_first_queued(&session.id).unwrap().is_some());
        assert!(store.dequeue_first_queued(&session.id).unwrap().is_none());
    }

    #[test]
    fn queued_messages_reorder_and_delete() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("Q", "chat").unwrap();

        let a = store
            .enqueue_message(&session.id, &text_parts("a"))
            .unwrap();
        let b = store
            .enqueue_message(&session.id, &text_parts("b"))
            .unwrap();
        let c = store
            .enqueue_message(&session.id, &text_parts("c"))
            .unwrap();

        assert!(store.reorder_queued_message(&session.id, &c.id, 0).unwrap());
        let listed = store.list_queued_messages(&session.id).unwrap();
        assert_eq!(
            listed.iter().map(|q| q.id.as_str()).collect::<Vec<_>>(),
            vec![c.id.as_str(), a.id.as_str(), b.id.as_str()]
        );

        assert!(store.delete_queued_message(&session.id, &a.id).unwrap());
        assert!(!store.delete_queued_message(&session.id, &a.id).unwrap());
        let listed = store.list_queued_messages(&session.id).unwrap();
        assert_eq!(
            listed.iter().map(|q| q.id.as_str()).collect::<Vec<_>>(),
            vec![c.id.as_str(), b.id.as_str()]
        );
    }

    #[test]
    fn queued_messages_cap_and_empty_parts() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("Q", "chat").unwrap();

        for i in 0..20 {
            store
                .enqueue_message(&session.id, &text_parts(&format!("m{i}")))
                .unwrap();
        }
        assert!(
            store
                .enqueue_message(&session.id, &text_parts("overflow"))
                .is_err()
        );

        assert!(store.enqueue_message(&session.id, &[]).is_err());
    }

    #[test]
    fn insert_message_with_id_roundtrip() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("M", "chat").unwrap();

        store
            .insert_message_with_id(
                "fixed-id",
                &session.id,
                None,
                MessageRole::User,
                &text_parts("steered"),
                None,
            )
            .unwrap();
        let msgs = store.list_messages(&session.id).unwrap();
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].id, "fixed-id");
        assert_eq!(msgs[0].role, MessageRole::User);
    }

    #[test]
    fn malformed_fts_queries_do_not_error() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("FTS", "chat").unwrap();
        store
            .insert_message(
                &session.id,
                None,
                MessageRole::User,
                &text_parts("hello world"),
                None,
            )
            .unwrap();

        let hits = store.search_messages_fts("hello (", 10).unwrap();
        assert_eq!(hits.len(), 1);
        for query in ["and", "foo:bar", "-foo", "\"", "NEAR(", "*"] {
            assert!(
                store.search_messages_fts(query, 10).is_ok(),
                "query {query:?} should not error"
            );
        }
    }

    #[test]
    fn prune_run_deltas_keeps_structural_events() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("Prune", "chat").unwrap();
        let run = store.create_run(&session.id, "m").unwrap();

        store
            .append_session_event(
                &run.id,
                &session.id,
                RunEventKind::RunStarted {
                    model: "m".to_string(),
                },
            )
            .unwrap();
        store
            .append_session_event(
                &run.id,
                &session.id,
                RunEventKind::TextDelta {
                    delta: "partial".to_string(),
                },
            )
            .unwrap();
        store
            .append_session_event(
                &run.id,
                &session.id,
                RunEventKind::MessageCommitted {
                    message_id: "msg".to_string(),
                    role: MessageRole::Assistant,
                },
            )
            .unwrap();
        // Simulates an event after the last commit (e.g. run_completed).
        store
            .append_session_event(
                &run.id,
                &session.id,
                RunEventKind::ToolOutput {
                    tool_call_id: "c".to_string(),
                    chunk: "late".to_string(),
                },
            )
            .unwrap();

        let removed = store.prune_run_deltas(&session.id, &run.id).unwrap();
        assert_eq!(removed, 1);
        let kinds: Vec<_> = store
            .list_events_after(&session.id, 0)
            .unwrap()
            .iter()
            .map(|e| e.kind.event_type())
            .collect();
        assert!(!kinds.contains(&"text_delta"));
        assert!(kinds.contains(&"run_started"));
        assert!(kinds.contains(&"message_committed"));
        assert!(kinds.contains(&"tool_output"));
    }

    #[test]
    fn run_start_seq_points_at_first_event() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("Seq", "chat").unwrap();

        let first = store.create_run(&session.id, "m").unwrap();
        assert_eq!(first.start_seq, 1);
        store
            .append_session_event(
                &first.id,
                &session.id,
                RunEventKind::TextDelta {
                    delta: "a".to_string(),
                },
            )
            .unwrap();

        let second = store.create_run(&session.id, "m").unwrap();
        assert_eq!(second.start_seq, 2);
    }

    fn attachment_part(id: &str, filename: &str) -> ContentPart {
        ContentPart::Attachment {
            id: id.to_string(),
            filename: filename.to_string(),
            mime_type: "text/markdown".to_string(),
            size_bytes: 42,
        }
    }

    #[test]
    fn attachments_crud_linking_and_protection() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("Uploads", "chat").unwrap();

        let rec = store
            .insert_attachment(
                "att-1",
                None,
                "notes.md",
                "text/markdown",
                42,
                "abc123-notes.md",
                "deadbeef",
            )
            .unwrap();
        assert_eq!(rec.id, "att-1");
        assert_eq!(rec.session_id, None);
        assert!(rec.message_id.is_none());

        let fetched = store.get_attachment("att-1").unwrap().unwrap();
        assert_eq!(fetched.storage_name, "abc123-notes.md");
        assert_eq!(fetched.size_bytes, 42);
        assert!(store.get_attachment("missing").unwrap().is_none());

        let by_ids = store
            .get_attachments_by_ids(&["att-1".to_string(), "missing".to_string()])
            .unwrap();
        assert_eq!(by_ids.len(), 1);
        assert!(store.get_attachments_by_ids(&[]).unwrap().is_empty());

        store
            .link_attachments_to_session(&["att-1".to_string()], &session.id)
            .unwrap();
        assert_eq!(
            store.get_attachment("att-1").unwrap().unwrap().session_id,
            Some(session.id.clone())
        );

        let msg = store
            .insert_message(
                &session.id,
                None,
                MessageRole::User,
                &[ContentPart::Text {
                    text: "see attached".to_string(),
                }],
                None,
            )
            .unwrap();
        store
            .link_attachments_to_message(&["att-1".to_string()], &session.id, &msg.id)
            .unwrap();
        let linked = store.get_attachment("att-1").unwrap().unwrap();
        assert_eq!(linked.message_id.as_deref(), Some(msg.id.as_str()));

        // A message-linked attachment must not be deletable as "unattached".
        assert!(
            store
                .delete_unattached_attachment("att-1")
                .unwrap()
                .is_none()
        );
        assert!(store.get_attachment("att-1").unwrap().is_some());

        let names = store
            .list_session_attachment_storage_names(&session.id)
            .unwrap();
        assert_eq!(names, vec!["abc123-notes.md".to_string()]);
    }

    #[test]
    fn attachments_delete_unattached_and_prune_orphans() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("Prune", "chat").unwrap();

        store
            .insert_attachment("old-1", None, "old.txt", "text/plain", 1, "old-1.txt", "h")
            .unwrap();
        store
            .insert_attachment(
                "fresh-1",
                None,
                "fresh.txt",
                "text/plain",
                1,
                "fresh-1.txt",
                "h",
            )
            .unwrap();
        store
            .insert_attachment(
                "linked-1",
                Some(&session.id),
                "linked.txt",
                "text/plain",
                1,
                "linked-1.txt",
                "h",
            )
            .unwrap();

        // Overwrite created_at deterministically: old is older than the cutoff.
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE attachments SET created_at = '2020-01-01T00:00:00+00:00' WHERE id = 'old-1'",
                [],
            )
            .unwrap();
            conn.execute(
                "UPDATE attachments SET created_at = '2020-01-02T00:00:00+00:00' WHERE id = 'linked-1'",
                [],
            )
            .unwrap();
        }

        // A session-linked row is not an orphan (session_id IS NOT NULL).
        // A queued message referencing an attachment keeps its session_id NULL,
        // but a *fresh* timestamp protects it from pruning.
        store
            .enqueue_message(&session.id, &[attachment_part("fresh-1", "fresh.txt")])
            .unwrap();

        let pruned = store
            .prune_orphan_attachments("2025-01-01T00:00:00+00:00")
            .unwrap();
        assert_eq!(pruned, vec!["old-1.txt".to_string()]);
        assert!(store.get_attachment("old-1").unwrap().is_none());
        assert!(store.get_attachment("fresh-1").unwrap().is_some());
        assert!(store.get_attachment("linked-1").unwrap().is_some());

        // delete_unattached_attachment removes an unlinked upload...
        let deleted = store.delete_unattached_attachment("fresh-1").unwrap();
        assert_eq!(deleted.unwrap().id, "fresh-1");
        assert!(store.get_attachment("fresh-1").unwrap().is_none());
    }

    #[test]
    fn attachment_parts_persist_enqueue_and_fts_search() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("Attach", "chat").unwrap();

        let queued = store
            .enqueue_message(
                &session.id,
                &[
                    ContentPart::Text {
                        text: "check this".to_string(),
                    },
                    attachment_part("att-x", "quarterly-report.md"),
                ],
            )
            .unwrap();
        assert_eq!(queued.parts.len(), 2);
        assert!(store.list_queued_messages(&session.id).unwrap()[0]
            .parts
            .iter()
            .any(|p| matches!(p, ContentPart::Attachment { filename, .. } if filename == "quarterly-report.md")));

        let msg = store
            .insert_message(
                &session.id,
                None,
                MessageRole::User,
                &[
                    ContentPart::Text {
                        text: "check this".to_string(),
                    },
                    attachment_part("att-y", "budget-2027.xlsx"),
                ],
                None,
            )
            .unwrap();

        let hits = store.search_messages_fts("budget-2027", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].message_id, msg.id);
    }

    #[test]
    fn get_sessions_by_ids_fetches_in_one_query() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let a = store.create_session("A", "chat").unwrap();
        let b = store.create_session("B", "cron").unwrap();
        let _c = store.create_session("C", "chat").unwrap();

        let ids = vec![a.id.clone(), b.id.clone(), "missing".to_string()];
        let found = store.get_sessions_by_ids(&ids).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[&a.id].title, "A");
        assert_eq!(found[&b.id].source, "cron");
        assert!(found[&b.id].profile_slug.is_none());

        assert!(store.get_sessions_by_ids(&[]).unwrap().is_empty());
    }

    #[test]
    fn list_messages_after_id_returns_only_later_messages() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("Paging", "chat").unwrap();
        let mut ids = Vec::new();
        for i in 0..3 {
            let msg = store
                .insert_message(
                    &session.id,
                    None,
                    MessageRole::User,
                    &text_parts(&format!("m{i}")),
                    None,
                )
                .unwrap();
            ids.push(msg.id);
        }

        assert_eq!(
            store
                .list_messages_after_id(&session.id, None)
                .unwrap()
                .len(),
            3
        );
        let after_first = store
            .list_messages_after_id(&session.id, Some(&ids[0]))
            .unwrap();
        assert_eq!(
            after_first
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec![ids[1].as_str(), ids[2].as_str()]
        );
        let after_last = store
            .list_messages_after_id(&session.id, Some(&ids[2]))
            .unwrap();
        assert!(after_last.is_empty());

        // An unknown anchor falls back to the full list.
        assert_eq!(
            store
                .list_messages_after_id(&session.id, Some("nope"))
                .unwrap()
                .len(),
            3
        );
    }

    #[test]
    fn prune_run_deltas_also_drops_tool_output_up_to_the_commit() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("Prune tools", "chat").unwrap();
        let run = store.create_run(&session.id, "m").unwrap();

        store
            .append_session_event(
                &run.id,
                &session.id,
                RunEventKind::ToolStarted {
                    tool_call_id: "c1".to_string(),
                    name: "shell".to_string(),
                    arguments: serde_json::json!({}),
                },
            )
            .unwrap();
        store
            .append_session_event(
                &run.id,
                &session.id,
                RunEventKind::ToolOutput {
                    tool_call_id: "c1".to_string(),
                    chunk: "streamed chunk".to_string(),
                },
            )
            .unwrap();
        store
            .append_session_event(
                &run.id,
                &session.id,
                RunEventKind::ToolFinished {
                    tool_call_id: "c1".to_string(),
                    content: "done".to_string(),
                    is_error: false,
                    duration_ms: None,
                },
            )
            .unwrap();
        store
            .append_session_event(
                &run.id,
                &session.id,
                RunEventKind::MessageCommitted {
                    message_id: "msg".to_string(),
                    role: MessageRole::Assistant,
                },
            )
            .unwrap();
        // A late chunk after the commit is kept (mirrors live streaming).
        store
            .append_session_event(
                &run.id,
                &session.id,
                RunEventKind::ToolOutput {
                    tool_call_id: "c1".to_string(),
                    chunk: "late".to_string(),
                },
            )
            .unwrap();

        assert_eq!(store.prune_run_deltas(&session.id, &run.id).unwrap(), 1);
        let kinds: Vec<_> = store
            .list_events_after(&session.id, 0)
            .unwrap()
            .iter()
            .map(|e| e.kind.event_type())
            .collect();
        assert!(kinds.contains(&"tool_started"));
        assert!(kinds.contains(&"tool_finished"));
        assert!(kinds.contains(&"message_committed"));
        assert_eq!(
            kinds.iter().filter(|k| **k == "tool_output").count(),
            1,
            "only the late chunk survives"
        );
    }

    #[test]
    fn checkpoint_wal_passive_runs() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("WAL", "chat").unwrap();
        store
            .insert_message(&session.id, None, MessageRole::User, &text_parts("x"), None)
            .unwrap();
        store.checkpoint_wal_passive().unwrap();
    }

    #[test]
    fn auto_vacuum_incremental_on_new_db_and_migrates_legacy_db() {
        let dir = tempdir().unwrap();
        let fresh = ProfileStore::open(&dir.path().join("fresh.db")).unwrap();
        assert_eq!(fresh.storage_stats().unwrap().auto_vacuum, 2);

        // Simulate a legacy DB created with SQLite default auto_vacuum = 0 (NONE).
        let legacy_path = dir.path().join("legacy.db");
        {
            let conn = Connection::open(&legacy_path).unwrap();
            conn.execute_batch(
                "PRAGMA auto_vacuum = NONE;
                 CREATE TABLE legacy_marker (id INTEGER PRIMARY KEY);",
            )
            .unwrap();
        }

        // Disabled migration preserves auto_vacuum = 0.
        let untouched = ProfileStore::open_with_options(&legacy_path, false).unwrap();
        assert_eq!(untouched.storage_stats().unwrap().auto_vacuum, 0);
        drop(untouched);

        // Enabled migration performs one-shot VACUUM -> INCREMENTAL (2).
        let migrated = ProfileStore::open_with_options(&legacy_path, true).unwrap();
        assert_eq!(migrated.storage_stats().unwrap().auto_vacuum, 2);
    }

    #[test]
    fn retention_purges_by_cutoff_cascades_preserves_usage_and_protects_running_runs() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();

        let now = Utc::now();
        let days_ago = |d: i64| (now - ChronoDuration::days(d)).to_rfc3339();

        // 1. Old archived session (40d) with message, attachment, finished run & tool execution.
        let s_arch_old = store.create_session("Old archived", "chat").unwrap();
        store
            .update_session(&s_arch_old.id, None, Some(true), None)
            .unwrap();
        store
            .insert_message(
                &s_arch_old.id,
                None,
                MessageRole::User,
                &text_parts("unique_archived_fts_needle"),
                None,
            )
            .unwrap();
        store
            .insert_attachment(
                "att-old",
                Some(&s_arch_old.id),
                "old.txt",
                "text/plain",
                42,
                "att-old",
                "deadbeef",
            )
            .unwrap();
        let r_arch_old = store.create_run(&s_arch_old.id, "m").unwrap();
        store
            .append_session_event(
                &r_arch_old.id,
                &s_arch_old.id,
                RunEventKind::TextDelta {
                    delta: "hi".to_string(),
                },
            )
            .unwrap();
        store
            .record_tool_execution(&r_arch_old.id, &s_arch_old.id, "tc1", "fs", None, 10, false)
            .unwrap();
        store
            .finish_run(&r_arch_old.id, "completed", None, None)
            .unwrap();

        // 2. Old archived session WITH an active running run -> must NOT be deleted.
        let s_arch_running = store.create_session("Archived running", "chat").unwrap();
        store
            .update_session(&s_arch_running.id, None, Some(true), None)
            .unwrap();
        let r_arch_running = store.create_run(&s_arch_running.id, "m").unwrap();
        store
            .append_session_event(
                &r_arch_running.id,
                &s_arch_running.id,
                RunEventKind::TextDelta {
                    delta: "live".to_string(),
                },
            )
            .unwrap();

        // 3. Old inactive non-archived session (100d).
        let s_inactive = store.create_session("Inactive", "chat").unwrap();
        store
            .insert_message(
                &s_inactive.id,
                None,
                MessageRole::User,
                &text_parts("unique_inactive_fts_needle"),
                None,
            )
            .unwrap();

        // 4. Recent session (2d) with an old finished run (15d) + a running run.
        let s_recent = store.create_session("Recent", "chat").unwrap();
        let r_old_finished = store.create_run(&s_recent.id, "m").unwrap();
        store
            .append_session_event(
                &r_old_finished.id,
                &s_recent.id,
                RunEventKind::TextDelta {
                    delta: "old event".to_string(),
                },
            )
            .unwrap();
        store
            .record_tool_execution(
                &r_old_finished.id,
                &s_recent.id,
                "tc2",
                "shell",
                None,
                25,
                false,
            )
            .unwrap();
        let usage = TokenUsage {
            prompt_tokens: 1_000,
            completion_tokens: 200,
            total_tokens: 1_200,
            ..Default::default()
        };
        store
            .finish_run(&r_old_finished.id, "completed", None, Some(&usage))
            .unwrap();
        let r_active = store.create_run(&s_recent.id, "m").unwrap();
        let ev_active = store
            .append_session_event(
                &r_active.id,
                &s_recent.id,
                RunEventKind::TextDelta {
                    delta: "active event".to_string(),
                },
            )
            .unwrap();

        // Backdate timestamps directly in SQLite to simulate aged rows.
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE sessions SET updated_at = ?1 WHERE id IN (?2, ?3)",
                params![days_ago(40), s_arch_old.id, s_arch_running.id],
            )
            .unwrap();
            conn.execute(
                "UPDATE sessions SET updated_at = ?1 WHERE id = ?2",
                params![days_ago(100), s_inactive.id],
            )
            .unwrap();
            conn.execute(
                "UPDATE sessions SET updated_at = ?1 WHERE id = ?2",
                params![days_ago(2), s_recent.id],
            )
            .unwrap();
            conn.execute(
                "UPDATE runs SET started_at = ?1, finished_at = ?1 WHERE id = ?2",
                params![days_ago(15), r_old_finished.id],
            )
            .unwrap();
            conn.execute(
                "UPDATE run_events SET created_at = ?1 WHERE run_id IN (?2, ?3)",
                params![days_ago(15), r_old_finished.id, r_active.id],
            )
            .unwrap();
        }

        let cfg = RetentionConfig {
            enabled: true,
            archived_sessions_days: Some(30),
            inactive_sessions_days: Some(90),
            run_events_days: Some(7),
            vacuum: false,
        };

        // Preview matches apply 1:1 without mutating anything.
        let preview = store.preview_retention(&cfg, now).unwrap();
        assert_eq!(preview.archived_sessions, 1);
        assert_eq!(preview.inactive_sessions, 1);
        assert_eq!(preview.sessions_deleted, 2);
        assert_eq!(preview.messages_deleted, 2);
        assert_eq!(preview.run_events_deleted, 2); // 1 cascaded from s_arch_old + 1 from r_old_finished
        assert_eq!(preview.attachment_files, vec!["att-old".to_string()]);
        assert_eq!(store.storage_stats().unwrap().sessions_count, 4);

        // Apply retention.
        let applied = store.apply_retention(&cfg, now).unwrap();
        assert_eq!(applied.archived_sessions, preview.archived_sessions);
        assert_eq!(applied.inactive_sessions, preview.inactive_sessions);
        assert_eq!(applied.sessions_deleted, preview.sessions_deleted);
        assert_eq!(applied.messages_deleted, preview.messages_deleted);
        assert_eq!(applied.run_events_deleted, preview.run_events_deleted);
        assert_eq!(applied.attachment_files, preview.attachment_files);

        // Cascaded sessions and their FTS entries are gone.
        assert!(store.get_session(&s_arch_old.id).unwrap().is_none());
        assert!(store.get_session(&s_inactive.id).unwrap().is_none());
        assert!(
            store
                .search_messages_fts("unique_archived_fts_needle", 10)
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .search_messages_fts("unique_inactive_fts_needle", 10)
                .unwrap()
                .is_empty()
        );

        // Active-run sessions and running run_events are completely untouched.
        assert!(store.get_session(&s_arch_running.id).unwrap().is_some());
        assert_eq!(
            store
                .list_events_after(&s_arch_running.id, 0)
                .unwrap()
                .len(),
            1
        );
        assert!(store.get_session(&s_recent.id).unwrap().is_some());
        let recent_events = store.list_events_after(&s_recent.id, 0).unwrap();
        assert_eq!(recent_events.len(), 1);
        assert_eq!(recent_events[0].run_id, r_active.id);
        assert_eq!(recent_events[0].seq, ev_active.seq);

        // Old finished run + tool_execution + usage analytics remain intact!
        assert!(store.get_run(&r_old_finished.id).unwrap().is_some());
        let report = store
            .query_usage_stats(
                "2020-01-01T00:00:00Z",
                "2099-01-01T00:00:00Z",
                &std::collections::BTreeMap::new(),
            )
            .unwrap();
        assert_eq!(report.totals.prompt_tokens, 1_000);
        assert_eq!(report.totals.completion_tokens, 200);
        assert_eq!(report.tools.len(), 1);
        assert_eq!(report.tools[0].tool_name, "shell");

        // Monotonic seq stays above previously emitted seq even if all run_events of a session are purged.
        store
            .finish_run(&r_active.id, "completed", None, None)
            .unwrap();
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE runs SET started_at = ?1, finished_at = ?1 WHERE id = ?2",
                params![days_ago(15), r_active.id],
            )
            .unwrap();
        }
        let seq_before = store.latest_session_seq(&s_recent.id).unwrap();
        store.apply_retention(&cfg, now).unwrap();
        assert!(store.list_events_after(&s_recent.id, 0).unwrap().is_empty());
        assert_eq!(store.latest_session_seq(&s_recent.id).unwrap(), seq_before);
        let r_next = store.create_run(&s_recent.id, "m").unwrap();
        assert_eq!(r_next.start_seq, seq_before + 1);
        let ev_next = store
            .append_session_event(
                &r_next.id,
                &s_recent.id,
                RunEventKind::RunStarted {
                    model: "m".to_string(),
                },
            )
            .unwrap();
        assert_eq!(ev_next.seq, seq_before + 1);
    }

    #[test]
    fn vacuum_reclaims_freelist_pages_incrementally() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();
        let session = store.create_session("Big", "chat").unwrap();
        let big = "x".repeat(20_000);
        for _ in 0..40 {
            store
                .insert_message(
                    &session.id,
                    None,
                    MessageRole::User,
                    &text_parts(&big),
                    None,
                )
                .unwrap();
        }
        store.delete_session(&session.id).unwrap();

        let stats_before = store.storage_stats().unwrap();
        assert_eq!(stats_before.auto_vacuum, 2);
        assert!(stats_before.freelist_pages > 10);
        assert!(stats_before.free_bytes > 0);

        // Threshold above current freelist skips vacuum.
        let skipped = store
            .vacuum_free_pages(stats_before.freelist_pages + 100, false)
            .unwrap();
        assert!(!skipped.ran);

        // Running incremental vacuum reclaims the free pages.
        let vac = store.vacuum_free_pages(1, false).unwrap();
        assert!(vac.ran);
        assert_eq!(vac.mode, "incremental");
        assert!(vac.pages_freed > 0);
        assert!(vac.freed_bytes > 0);

        let stats_after = store.storage_stats().unwrap();
        assert!(stats_after.freelist_pages < stats_before.freelist_pages);
    }
}
