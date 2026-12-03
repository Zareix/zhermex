use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::{Duration, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
use zhermex_core::profile::validate_slug;
use zhermex_core::{Result, ZhermexError};

use crate::auth::{generate_token, hash_password, hash_token, verify_password};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum UserRole {
    Admin,
    User,
}

impl UserRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::User => "user",
        }
    }

    fn from_str(s: &str) -> Self {
        match s {
            "admin" => Self::Admin,
            _ => Self::User,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UserRecord {
    pub id: String,
    pub username: String,
    pub role: UserRole,
    pub default_profile_id: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProfileRecord {
    pub id: String,
    pub owner_user_id: String,
    pub slug: String,
    pub display_name: String,
    pub enabled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AuthTokenRecord {
    pub id: String,
    pub user_id: String,
    pub label: String,
    pub expires_at: Option<String>,
    pub last_used_at: Option<String>,
    pub created_at: String,
}

#[derive(Clone)]
pub struct GlobalStore {
    conn: Arc<Mutex<Connection>>,
}

impl GlobalStore {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)
            .map_err(|e| ZhermexError::Storage(format!("failed to open global.db: {e}")))?;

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
        let conn = self.conn.lock().expect("global db mutex poisoned");
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS users (
                id TEXT PRIMARY KEY,
                username TEXT NOT NULL UNIQUE COLLATE NOCASE,
                password_hash TEXT NOT NULL,
                role TEXT NOT NULL DEFAULT 'user',
                default_profile_id TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS profiles (
                id TEXT PRIMARY KEY,
                owner_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                slug TEXT NOT NULL UNIQUE,
                display_name TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_profiles_owner ON profiles(owner_user_id);

            CREATE TABLE IF NOT EXISTS auth_sessions (
                id TEXT PRIMARY KEY,
                user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                token_hash TEXT NOT NULL UNIQUE,
                label TEXT NOT NULL DEFAULT 'web',
                expires_at TEXT,
                last_used_at TEXT,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_auth_sessions_user ON auth_sessions(user_id);
            "#,
        )
        .map_err(|e| ZhermexError::Storage(format!("global.db migration failed: {e}")))?;
        Ok(())
    }

    pub fn user_count(&self) -> Result<i64> {
        let conn = self.conn.lock().expect("global db mutex poisoned");
        conn.query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))
            .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    pub fn create_user_with_default_profile(
        &self,
        username: &str,
        password: &str,
        role: UserRole,
        profile_slug: &str,
        profile_display_name: &str,
    ) -> Result<(UserRecord, ProfileRecord)> {
        let username = username.trim();
        if username.is_empty() || username.len() > 64 {
            return Err(ZhermexError::Validation(
                "username must be between 1 and 64 characters".to_string(),
            ));
        }
        validate_slug(profile_slug)?;
        let password_hash = hash_password(password)?;

        let user_id = Uuid::now_v7().to_string();
        let profile_id = Uuid::now_v7().to_string();
        let now = Utc::now().to_rfc3339();

        let mut conn = self.conn.lock().expect("global db mutex poisoned");
        let tx = conn
            .transaction()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        tx.execute(
            "INSERT INTO users (id, username, password_hash, role, default_profile_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                user_id,
                username,
                password_hash,
                role.as_str(),
                profile_id,
                now
            ],
        )
        .map_err(|e| map_unique_err(e, "username already exists"))?;

        tx.execute(
            "INSERT INTO profiles (id, owner_user_id, slug, display_name, enabled, created_at)
             VALUES (?1, ?2, ?3, ?4, 1, ?5)",
            params![profile_id, user_id, profile_slug, profile_display_name, now],
        )
        .map_err(|e| map_unique_err(e, "profile slug already exists"))?;

        tx.commit()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let user = UserRecord {
            id: user_id.clone(),
            username: username.to_string(),
            role,
            default_profile_id: profile_id.clone(),
            created_at: now.clone(),
        };
        let profile = ProfileRecord {
            id: profile_id,
            owner_user_id: user_id,
            slug: profile_slug.to_string(),
            display_name: profile_display_name.to_string(),
            enabled: true,
            created_at: now,
        };
        Ok((user, profile))
    }

    pub fn authenticate(&self, username: &str, password: &str) -> Result<UserRecord> {
        let conn = self.conn.lock().expect("global db mutex poisoned");
        let row: Option<(UserRecord, String)> = conn
            .query_row(
                "SELECT id, username, role, default_profile_id, created_at, password_hash
                 FROM users WHERE username = ?1",
                params![username.trim()],
                |row| {
                    let role_str: String = row.get(2)?;
                    Ok((
                        UserRecord {
                            id: row.get(0)?,
                            username: row.get(1)?,
                            role: UserRole::from_str(&role_str),
                            default_profile_id: row.get(3)?,
                            created_at: row.get(4)?,
                        },
                        row.get(5)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        match row {
            Some((user, hash)) if verify_password(password, &hash) => Ok(user),
            _ => Err(ZhermexError::Unauthorized(
                "invalid username or password".to_string(),
            )),
        }
    }

    pub fn get_user_by_username(&self, username: &str) -> Result<Option<UserRecord>> {
        let conn = self.conn.lock().expect("global db mutex poisoned");
        conn.query_row(
            "SELECT id, username, role, default_profile_id, created_at FROM users WHERE username = ?1",
            params![username.trim()],
            |row| {
                let role_str: String = row.get(2)?;
                Ok(UserRecord {
                    id: row.get(0)?,
                    username: row.get(1)?,
                    role: UserRole::from_str(&role_str),
                    default_profile_id: row.get(3)?,
                    created_at: row.get(4)?,
                })
            },
        )
        .optional()
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    pub fn create_auth_session(
        &self,
        user_id: &str,
        label: &str,
        ttl_days: Option<i64>,
    ) -> Result<(AuthTokenRecord, String)> {
        let (raw_token, token_hash) = generate_token();
        let id = Uuid::now_v7().to_string();
        let now = Utc::now();
        let created_at = now.to_rfc3339();
        let expires_at =
            ttl_days.map(|days| (now + Duration::days(days.clamp(1, 3650))).to_rfc3339());

        let conn = self.conn.lock().expect("global db mutex poisoned");
        conn.execute(
            "INSERT INTO auth_sessions (id, user_id, token_hash, label, expires_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, user_id, token_hash, label, expires_at, created_at],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        Ok((
            AuthTokenRecord {
                id,
                user_id: user_id.to_string(),
                label: label.to_string(),
                expires_at,
                last_used_at: None,
                created_at,
            },
            raw_token,
        ))
    }

    pub fn validate_auth_session(
        &self,
        raw_token: &str,
    ) -> Result<Option<(UserRecord, AuthTokenRecord)>> {
        let digest = hash_token(raw_token);
        let conn = self.conn.lock().expect("global db mutex poisoned");

        let row: Option<(UserRecord, AuthTokenRecord)> = conn
            .query_row(
                "SELECT u.id, u.username, u.role, u.default_profile_id, u.created_at,
                        s.id, s.user_id, s.label, s.expires_at, s.last_used_at, s.created_at
                 FROM auth_sessions s
                 INNER JOIN users u ON u.id = s.user_id
                 WHERE s.token_hash = ?1",
                params![digest],
                |row| {
                    let role_str: String = row.get(2)?;
                    Ok((
                        UserRecord {
                            id: row.get(0)?,
                            username: row.get(1)?,
                            role: UserRole::from_str(&role_str),
                            default_profile_id: row.get(3)?,
                            created_at: row.get(4)?,
                        },
                        AuthTokenRecord {
                            id: row.get(5)?,
                            user_id: row.get(6)?,
                            label: row.get(7)?,
                            expires_at: row.get(8)?,
                            last_used_at: row.get(9)?,
                            created_at: row.get(10)?,
                        },
                    ))
                },
            )
            .optional()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let Some((user, mut session)) = row else {
            return Ok(None);
        };

        if let Some(ref exp) = session.expires_at
            && let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(exp)
            && parsed < Utc::now()
        {
            let _ = conn.execute(
                "DELETE FROM auth_sessions WHERE id = ?1",
                params![session.id],
            );
            return Ok(None);
        }

        let now = Utc::now().to_rfc3339();
        let _ = conn.execute(
            "UPDATE auth_sessions SET last_used_at = ?1 WHERE id = ?2",
            params![now, session.id],
        );
        session.last_used_at = Some(now);

        Ok(Some((user, session)))
    }

    pub fn revoke_auth_session_by_token(&self, raw_token: &str) -> Result<bool> {
        let digest = hash_token(raw_token);
        let conn = self.conn.lock().expect("global db mutex poisoned");
        let affected = conn
            .execute(
                "DELETE FROM auth_sessions WHERE token_hash = ?1",
                params![digest],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(affected > 0)
    }

    pub fn revoke_auth_session_by_id(&self, user_id: &str, token_id: &str) -> Result<bool> {
        let conn = self.conn.lock().expect("global db mutex poisoned");
        let affected = conn
            .execute(
                "DELETE FROM auth_sessions WHERE id = ?1 AND user_id = ?2",
                params![token_id, user_id],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(affected > 0)
    }

    pub fn list_auth_sessions(&self, user_id: &str) -> Result<Vec<AuthTokenRecord>> {
        let conn = self.conn.lock().expect("global db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT id, user_id, label, expires_at, last_used_at, created_at
                 FROM auth_sessions WHERE user_id = ?1 ORDER BY created_at DESC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(params![user_id], |row| {
                Ok(AuthTokenRecord {
                    id: row.get(0)?,
                    user_id: row.get(1)?,
                    label: row.get(2)?,
                    expires_at: row.get(3)?,
                    last_used_at: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let mut items = Vec::new();
        for row in rows {
            items.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(items)
    }

    pub fn list_profiles_for_user(&self, user_id: &str) -> Result<Vec<ProfileRecord>> {
        let conn = self.conn.lock().expect("global db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT id, owner_user_id, slug, display_name, enabled, created_at
                 FROM profiles WHERE owner_user_id = ?1 ORDER BY created_at ASC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(params![user_id], |row| {
                let enabled_int: i64 = row.get(4)?;
                Ok(ProfileRecord {
                    id: row.get(0)?,
                    owner_user_id: row.get(1)?,
                    slug: row.get(2)?,
                    display_name: row.get(3)?,
                    enabled: enabled_int != 0,
                    created_at: row.get(5)?,
                })
            })
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn list_all_profiles(&self) -> Result<Vec<ProfileRecord>> {
        let conn = self.conn.lock().expect("global db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT id, owner_user_id, slug, display_name, enabled, created_at
                 FROM profiles ORDER BY created_at ASC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map([], |row| {
                let enabled_int: i64 = row.get(4)?;
                Ok(ProfileRecord {
                    id: row.get(0)?,
                    owner_user_id: row.get(1)?,
                    slug: row.get(2)?,
                    display_name: row.get(3)?,
                    enabled: enabled_int != 0,
                    created_at: row.get(5)?,
                })
            })
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn get_profile_for_user(
        &self,
        user_id: &str,
        id_or_slug: &str,
    ) -> Result<Option<ProfileRecord>> {
        let conn = self.conn.lock().expect("global db mutex poisoned");
        conn.query_row(
            "SELECT id, owner_user_id, slug, display_name, enabled, created_at
             FROM profiles
             WHERE owner_user_id = ?1 AND (id = ?2 OR slug = ?2)",
            params![user_id, id_or_slug],
            |row| {
                let enabled_int: i64 = row.get(4)?;
                Ok(ProfileRecord {
                    id: row.get(0)?,
                    owner_user_id: row.get(1)?,
                    slug: row.get(2)?,
                    display_name: row.get(3)?,
                    enabled: enabled_int != 0,
                    created_at: row.get(5)?,
                })
            },
        )
        .optional()
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    pub fn create_profile(
        &self,
        owner_user_id: &str,
        slug: &str,
        display_name: &str,
    ) -> Result<ProfileRecord> {
        validate_slug(slug)?;
        let id = Uuid::now_v7().to_string();
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("global db mutex poisoned");
        conn.execute(
            "INSERT INTO profiles (id, owner_user_id, slug, display_name, enabled, created_at)
             VALUES (?1, ?2, ?3, ?4, 1, ?5)",
            params![id, owner_user_id, slug, display_name, now],
        )
        .map_err(|e| map_unique_err(e, "profile slug already exists"))?;

        Ok(ProfileRecord {
            id,
            owner_user_id: owner_user_id.to_string(),
            slug: slug.to_string(),
            display_name: display_name.to_string(),
            enabled: true,
            created_at: now,
        })
    }
}

fn map_unique_err(err: rusqlite::Error, conflict_msg: &str) -> ZhermexError {
    if let rusqlite::Error::SqliteFailure(ref f, _) = err
        && f.code == rusqlite::ErrorCode::ConstraintViolation
    {
        return ZhermexError::Conflict(conflict_msg.to_string());
    }
    ZhermexError::Storage(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn user_lifecycle_auth_and_profile_isolation() {
        let dir = tempdir().unwrap();
        let store = GlobalStore::open(&dir.path().join("global.db")).unwrap();
        assert_eq!(store.user_count().unwrap(), 0);

        let (alice, alice_prof) = store
            .create_user_with_default_profile(
                "alice",
                "secret123",
                UserRole::Admin,
                "default",
                "Default",
            )
            .unwrap();
        assert_eq!(store.user_count().unwrap(), 1);

        let (bob, bob_prof) = store
            .create_user_with_default_profile("bob", "secret456", UserRole::User, "bob", "Bob")
            .unwrap();

        assert!(store.authenticate("alice", "secret123").is_ok());
        assert!(store.authenticate("alice", "wrong").is_err());

        let (tok_rec, raw) = store
            .create_auth_session(&alice.id, "web", Some(30))
            .unwrap();
        let validated = store.validate_auth_session(&raw).unwrap().unwrap();
        assert_eq!(validated.0.id, alice.id);
        assert_eq!(validated.1.id, tok_rec.id);

        // Isolation check
        assert!(
            store
                .get_profile_for_user(&alice.id, &alice_prof.slug)
                .unwrap()
                .is_some()
        );
        assert!(
            store
                .get_profile_for_user(&alice.id, &bob_prof.slug)
                .unwrap()
                .is_none()
        );
        assert!(
            store
                .get_profile_for_user(&bob.id, &bob_prof.slug)
                .unwrap()
                .is_some()
        );

        // Revocation
        assert!(store.revoke_auth_session_by_token(&raw).unwrap());
        assert!(store.validate_auth_session(&raw).unwrap().is_none());
    }
}
