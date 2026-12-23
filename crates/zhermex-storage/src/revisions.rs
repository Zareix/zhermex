use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
use zhermex_core::{Result, ZhermexError};

use crate::state::ProfileStore;

/// Maximum stored revisions kept per `(kind, target)` pair. Older rows are
/// pruned on every new revision so history growth stays bounded.
pub const MAX_CONTENT_REVISIONS_PER_TARGET: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct ContentRevisionMeta {
    pub id: String,
    /// `memory` or `skill`.
    pub kind: String,
    /// Memory target (`memory` | `user` | `soul`) or full skill slug.
    pub target: String,
    /// `created` | `updated` | `deleted` | `restored`.
    pub action: String,
    /// `api` | `tool` | `restore`.
    pub actor: String,
    /// `manual` | `requested` | `proactive` | `restore`.
    pub source: String,
    pub session_id: Option<String>,
    pub run_id: Option<String>,
    pub size_bytes: i64,
    pub files_count: i64,
    pub created_at: String,
}

/// Snapshot submitted by callers. For deletions, `files` holds the content
/// that was deleted so it can be restored later.
#[derive(Debug, Clone)]
pub struct ContentRevisionInput {
    pub kind: String,
    pub target: String,
    pub action: String,
    pub actor: String,
    pub source: String,
    pub session_id: Option<String>,
    pub run_id: Option<String>,
    pub files: Vec<(String, Vec<u8>)>,
}

#[derive(Debug, Clone)]
pub struct ContentRevisionRecord {
    pub meta: ContentRevisionMeta,
    pub files: Vec<(String, Vec<u8>)>,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredSnapshot {
    files: Vec<StoredFile>,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredFile {
    path: String,
    content_b64: String,
}

impl ProfileStore {
    pub fn record_content_revision(
        &self,
        input: ContentRevisionInput,
    ) -> Result<ContentRevisionMeta> {
        let id = Uuid::now_v7().to_string();
        let created_at = Utc::now().to_rfc3339();
        let size_bytes: i64 = input
            .files
            .iter()
            .map(|(_, bytes)| bytes.len() as i64)
            .sum();
        let files_count = input.files.len() as i64;
        let snapshot = StoredSnapshot {
            files: input
                .files
                .iter()
                .map(|(path, bytes)| StoredFile {
                    path: path.clone(),
                    content_b64: BASE64.encode(bytes),
                })
                .collect(),
        };
        let snapshot_json = serde_json::to_string(&snapshot)
            .map_err(|e| ZhermexError::Storage(format!("failed to encode revision: {e}")))?;

        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "INSERT INTO content_revisions
                (id, kind, target, action, actor, source, session_id, run_id,
                 snapshot_json, size_bytes, files_count, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                id,
                input.kind,
                input.target,
                input.action,
                input.actor,
                input.source,
                input.session_id,
                input.run_id,
                snapshot_json,
                size_bytes,
                files_count,
                created_at,
            ],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        // Keep only the newest N revisions for this target.
        conn.execute(
            "DELETE FROM content_revisions
             WHERE kind = ?1 AND target = ?2 AND id NOT IN (
                 SELECT id FROM content_revisions
                 WHERE kind = ?1 AND target = ?2
                 ORDER BY created_at DESC, id DESC
                 LIMIT ?3
             )",
            params![
                input.kind,
                input.target,
                MAX_CONTENT_REVISIONS_PER_TARGET as i64
            ],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok(ContentRevisionMeta {
            id,
            kind: input.kind,
            target: input.target,
            action: input.action,
            actor: input.actor,
            source: input.source,
            session_id: input.session_id,
            run_id: input.run_id,
            size_bytes,
            files_count,
            created_at,
        })
    }

    pub fn list_content_revisions(
        &self,
        kind: &str,
        target: &str,
    ) -> Result<Vec<ContentRevisionMeta>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT id, kind, target, action, actor, source, session_id, run_id,
                        size_bytes, files_count, created_at
                 FROM content_revisions
                 WHERE kind = ?1 AND target = ?2
                 ORDER BY created_at DESC, id DESC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![kind, target], row_to_meta)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    /// Distinct targets that have at least one revision for `kind`.
    pub fn list_content_revision_targets(&self, kind: &str) -> Result<Vec<String>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT target FROM content_revisions
                 WHERE kind = ?1 ORDER BY target ASC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![kind], |row| row.get::<_, String>(0))
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn has_content_revisions(&self, kind: &str, target: &str) -> Result<bool> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM content_revisions
                 WHERE kind = ?1 AND target = ?2
                 LIMIT 1",
                params![kind, target],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(exists.is_some())
    }

    pub fn get_previous_content_revision(
        &self,
        current: &ContentRevisionMeta,
    ) -> Result<Option<ContentRevisionRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let row = conn
            .query_row(
                "SELECT id, kind, target, action, actor, source, session_id, run_id,
                        size_bytes, files_count, created_at, snapshot_json
                 FROM content_revisions
                 WHERE kind = ?1 AND target = ?2
                   AND (created_at < ?3 OR (created_at = ?3 AND id < ?4))
                 ORDER BY created_at DESC, id DESC
                 LIMIT 1",
                params![current.kind, current.target, current.created_at, current.id],
                |row| {
                    let meta = row_to_meta(row)?;
                    let snapshot_json: String = row.get(11)?;
                    Ok((meta, snapshot_json))
                },
            )
            .optional()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        decode_revision_row(row)
    }

    pub fn get_content_revision(&self, id: &str) -> Result<Option<ContentRevisionRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let row = conn
            .query_row(
                "SELECT id, kind, target, action, actor, source, session_id, run_id,
                        size_bytes, files_count, created_at, snapshot_json
                 FROM content_revisions WHERE id = ?1",
                params![id],
                |row| {
                    let meta = row_to_meta(row)?;
                    let snapshot_json: String = row.get(11)?;
                    Ok((meta, snapshot_json))
                },
            )
            .optional()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        decode_revision_row(row)
    }
}

fn decode_revision_row(
    row: Option<(ContentRevisionMeta, String)>,
) -> Result<Option<ContentRevisionRecord>> {
    let Some((meta, snapshot_json)) = row else {
        return Ok(None);
    };
    let snapshot: StoredSnapshot = serde_json::from_str(&snapshot_json)
        .map_err(|e| ZhermexError::Storage(format!("corrupt revision snapshot: {e}")))?;
    let mut files = Vec::with_capacity(snapshot.files.len());
    for file in snapshot.files {
        let bytes = BASE64
            .decode(file.content_b64)
            .map_err(|e| ZhermexError::Storage(format!("corrupt revision file: {e}")))?;
        files.push((file.path, bytes));
    }
    Ok(Some(ContentRevisionRecord { meta, files }))
}

fn row_to_meta(row: &rusqlite::Row<'_>) -> rusqlite::Result<ContentRevisionMeta> {
    Ok(ContentRevisionMeta {
        id: row.get(0)?,
        kind: row.get(1)?,
        target: row.get(2)?,
        action: row.get(3)?,
        actor: row.get(4)?,
        source: row.get(5)?,
        session_id: row.get(6)?,
        run_id: row.get(7)?,
        size_bytes: row.get(8)?,
        files_count: row.get(9)?,
        created_at: row.get(10)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn input(target: &str, content: &str) -> ContentRevisionInput {
        ContentRevisionInput {
            kind: "memory".to_string(),
            target: target.to_string(),
            action: "updated".to_string(),
            actor: "api".to_string(),
            source: "manual".to_string(),
            session_id: None,
            run_id: None,
            files: vec![("MEMORY.md".to_string(), content.as_bytes().to_vec())],
        }
    }

    #[test]
    fn records_lists_gets_and_prunes_revisions() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(&dir.path().join("state.db")).unwrap();

        let first = store
            .record_content_revision(input("memory", "v1"))
            .unwrap();
        assert_eq!(first.kind, "memory");
        assert_eq!(first.size_bytes, 2);
        assert_eq!(first.files_count, 1);

        let mut meta_repeat = input("memory", "v2");
        meta_repeat.session_id = Some("s1".to_string());
        meta_repeat.run_id = Some("r1".to_string());
        meta_repeat.source = "proactive".to_string();
        let second = store.record_content_revision(meta_repeat).unwrap();
        assert_eq!(second.session_id.as_deref(), Some("s1"));

        let list = store.list_content_revisions("memory", "memory").unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(
            store.list_content_revision_targets("memory").unwrap(),
            vec!["memory".to_string()]
        );
        assert_eq!(list[0].id, second.id);
        assert_eq!(list[1].id, first.id);

        let rec = store.get_content_revision(&second.id).unwrap().unwrap();
        assert_eq!(rec.files, vec![("MEMORY.md".to_string(), b"v2".to_vec())]);
        assert!(store.get_content_revision("missing").unwrap().is_none());
        assert!(store.has_content_revisions("memory", "memory").unwrap());
        assert!(!store.has_content_revisions("memory", "user").unwrap());
        let prev = store
            .get_previous_content_revision(&second)
            .unwrap()
            .unwrap();
        assert_eq!(prev.meta.id, first.id);
        assert_eq!(prev.files, vec![("MEMORY.md".to_string(), b"v1".to_vec())]);
        assert!(
            store
                .get_previous_content_revision(&first)
                .unwrap()
                .is_none()
        );

        // Other targets are isolated.
        store.record_content_revision(input("user", "u1")).unwrap();
        assert_eq!(
            store
                .list_content_revisions("memory", "memory")
                .unwrap()
                .len(),
            2
        );

        // Retention keeps only the newest MAX_CONTENT_REVISIONS_PER_TARGET.
        let mut newest_id = String::new();
        for i in 0..(MAX_CONTENT_REVISIONS_PER_TARGET + 5) {
            newest_id = store
                .record_content_revision(input("soul", &format!("v{i}")))
                .unwrap()
                .id;
        }
        let soul = store.list_content_revisions("memory", "soul").unwrap();
        assert_eq!(soul.len(), MAX_CONTENT_REVISIONS_PER_TARGET);
        assert_eq!(soul[0].id, newest_id);
    }
}
