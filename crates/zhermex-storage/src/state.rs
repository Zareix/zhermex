use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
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
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SessionSearchHit {
    pub session_id: String,
    pub message_id: String,
    pub snippet: String,
}

#[derive(Clone)]
pub struct ProfileStore {
    conn: Arc<Mutex<Connection>>,
}

impl ProfileStore {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)
            .map_err(|e| ZhermexError::Storage(format!("failed to open state.db: {e}")))?;

        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        store.migrate()?;
        Ok(store)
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
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_sessions_updated ON sessions(updated_at DESC);

            CREATE TABLE IF NOT EXISTS runs (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                status TEXT NOT NULL,
                started_at TEXT NOT NULL,
                finished_at TEXT,
                error TEXT,
                last_seq INTEGER NOT NULL DEFAULT 0,
                model_used TEXT,
                usage_json TEXT
            );

            CREATE INDEX IF NOT EXISTS idx_runs_session ON runs(session_id, started_at DESC);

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
                next_run_at TEXT,
                last_run_at TEXT,
                last_status TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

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
            "#,
        )
        .map_err(|e| ZhermexError::Storage(format!("state.db migration failed: {e}")))?;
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
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn list_sessions(&self, limit: i64) -> Result<Vec<SessionRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT id, title, source, cron_id, model_override, archived, summary, created_at, updated_at
                 FROM sessions
                 WHERE archived = 0
                 ORDER BY updated_at DESC
                 LIMIT ?1",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(params![limit], |row| {
                let archived_int: i64 = row.get(5)?;
                Ok(SessionRecord {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    source: row.get(2)?,
                    cron_id: row.get(3)?,
                    model_override: row.get(4)?,
                    archived: archived_int != 0,
                    summary: row.get(6)?,
                    created_at: row.get(7)?,
                    updated_at: row.get(8)?,
                })
            })
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn insert_message(
        &self,
        session_id: &str,
        run_id: Option<&str>,
        role: &str,
        content_json: &str,
        plain_text: &str,
    ) -> Result<String> {
        let id = Uuid::now_v7().to_string();
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "INSERT INTO messages (id, session_id, run_id, role, content_json, plain_text, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, session_id, run_id, role, content_json, plain_text, now],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        conn.execute(
            "UPDATE sessions SET updated_at = ?1 WHERE id = ?2",
            params![now, session_id],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(id)
    }

    pub fn search_messages_fts(&self, query: &str, limit: i64) -> Result<Vec<SessionSearchHit>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT session_id, id, snippet(messages_fts, 2, '[', ']', '...', 16)
                 FROM messages_fts
                 WHERE messages_fts MATCH ?1
                 ORDER BY rank
                 LIMIT ?2",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(params![query, limit], |row| {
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn state_db_migrations_and_fts5_search() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();

        let session = store.create_session("NixOS setup", "chat").unwrap();
        store
            .insert_message(
                &session.id,
                None,
                "user",
                r#"[{"type":"text","text":"Configure Bark notifications with Zhermex"}]"#,
                "Configure Bark notifications with Zhermex",
            )
            .unwrap();

        let hits = store.search_messages_fts("Bark", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].session_id, session.id);
        assert!(hits[0].snippet.contains("Bark"));
    }
}
