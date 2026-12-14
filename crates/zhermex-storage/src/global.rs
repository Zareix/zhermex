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
    /// Visual identity rendered by the `bot-avatars` package on the frontend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<ProfileAvatar>,
}

/// The 18 `bot-avatars` body types (mirrors the package's catalogue).
pub const BOT_AVATAR_TYPES: [&str; 18] = [
    "clover", "flower", "triangle", "square", "blob", "ghost", "circle", "drop", "star", "droid",
    "mech", "alien", "hexagon", "cat", "cloud", "pill", "pebble", "puddle",
];

/// Visual identity of a profile, stored as JSON in `profiles.avatar_json`.
/// Frontend renders it with the `bot-avatars` package.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct ProfileAvatar {
    /// One of the 18 bot-avatars body types (default "clover").
    #[serde(default = "default_bot_avatar_type")]
    pub bot: String,
    /// Optional body colour override (`#rrggbb`).
    pub color: Option<String>,
    /// fabric | plastic | crisp | smooth | flat (default fabric).
    pub shading: Option<String>,
    /// none | beret | beanie | party | crown (default none).
    pub hat: Option<String>,
    /// none | round | square | shades (default none).
    pub glasses: Option<String>,
    pub headphones: Option<bool>,
    pub bow_tie: Option<bool>,
    /// eyes | mouth (default eyes).
    pub face: Option<String>,
}

fn default_bot_avatar_type() -> String {
    "clover".to_string()
}

fn is_hex_color(s: &str) -> bool {
    let hex = s.strip_prefix('#').unwrap_or(s);
    (3..=8).contains(&hex.len()) && hex.chars().all(|c| c.is_ascii_hexdigit())
}

impl ProfileAvatar {
    pub fn validate(&self) -> Result<()> {
        if !BOT_AVATAR_TYPES.contains(&self.bot.as_str()) {
            return Err(ZhermexError::Validation(format!(
                "unknown bot avatar type '{}' (expected one of: {})",
                self.bot,
                BOT_AVATAR_TYPES.join(", ")
            )));
        }
        const SHADINGS: [&str; 5] = ["fabric", "plastic", "crisp", "smooth", "flat"];
        const HATS: [&str; 5] = ["none", "beret", "beanie", "party", "crown"];
        const GLASSES: [&str; 4] = ["none", "round", "square", "shades"];
        const FACES: [&str; 2] = ["eyes", "mouth"];
        for (value, allowed, what) in [
            (self.shading.as_deref(), &SHADINGS[..], "shading"),
            (self.hat.as_deref(), &HATS[..], "hat"),
            (self.glasses.as_deref(), &GLASSES[..], "glasses"),
            (self.face.as_deref(), &FACES[..], "face"),
        ] {
            if let Some(value) = value
                && !allowed.contains(&value)
            {
                return Err(ZhermexError::Validation(format!(
                    "unknown avatar {what} '{value}'"
                )));
            }
        }
        if let Some(color) = &self.color
            && !is_hex_color(color)
        {
            return Err(ZhermexError::Validation(
                "avatar color must be a hex colour like #ff5c8a".to_string(),
            ));
        }
        Ok(())
    }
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ApnsEnvironment {
    Sandbox,
    #[default]
    Production,
}

impl ApnsEnvironment {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Sandbox => "sandbox",
            Self::Production => "production",
        }
    }

    fn from_str(s: &str) -> Self {
        match s {
            "sandbox" => Self::Sandbox,
            _ => Self::Production,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ApnsDeviceRecord {
    pub id: String,
    pub user_id: String,
    pub device_token: String,
    pub environment: ApnsEnvironment,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_to_start_token: Option<String>,
    pub label: String,
    pub created_at: String,
    pub updated_at: String,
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
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        conn.pragma_update(None, "cache_size", -4096_i64)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        conn.pragma_update(None, "temp_store", "MEMORY")
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        conn.pragma_update(None, "mmap_size", 8_388_608_i64)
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
                created_at TEXT NOT NULL,
                avatar_json TEXT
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
            CREATE INDEX IF NOT EXISTS idx_auth_sessions_expires ON auth_sessions(expires_at);

            CREATE TABLE IF NOT EXISTS apns_devices (
                id TEXT PRIMARY KEY,
                user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                device_token TEXT NOT NULL UNIQUE,
                environment TEXT NOT NULL DEFAULT 'production',
                push_to_start_token TEXT,
                label TEXT NOT NULL DEFAULT 'iPhone',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_apns_devices_user ON apns_devices(user_id);
            "#,
        )
        .map_err(|e| ZhermexError::Storage(format!("global.db migration failed: {e}")))?;

        // Additive migration for databases created before profile avatars.
        let has_avatar_json: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('profiles') WHERE name = 'avatar_json'",
                [],
                |row| row.get(0),
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        if has_avatar_json == 0 {
            conn.execute_batch("ALTER TABLE profiles ADD COLUMN avatar_json TEXT")
                .map_err(|e| ZhermexError::Storage(format!("global.db migration failed: {e}")))?;
        }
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
            avatar: None,
        };
        Ok((user, profile))
    }

    pub fn authenticate(&self, username: &str, password: &str) -> Result<UserRecord> {
        // The mutex must not be held across the (deliberately slow) Argon2id
        // verification: nothing else can touch global.db meanwhile.
        let row: Option<(UserRecord, String)> = {
            let conn = self.conn.lock().expect("global db mutex poisoned");
            conn.query_row(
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
            .map_err(|e| ZhermexError::Storage(e.to_string()))?
        };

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

    /// A session's `last_used_at` is only rewritten when it is older than this,
    /// so every authenticated request does not cost a WAL write.
    const LAST_USED_DEBOUNCE_SECONDS: i64 = 300;

    pub fn validate_auth_session(
        &self,
        raw_token: &str,
    ) -> Result<Option<(UserRecord, AuthTokenRecord)>> {
        let digest = hash_token(raw_token);
        let conn = self.conn.lock().expect("global db mutex poisoned");

        let row: Option<(UserRecord, AuthTokenRecord)> = conn
            .prepare_cached(
                "SELECT u.id, u.username, u.role, u.default_profile_id, u.created_at,
                        s.id, s.user_id, s.label, s.expires_at, s.last_used_at, s.created_at
                 FROM auth_sessions s
                 INNER JOIN users u ON u.id = s.user_id
                 WHERE s.token_hash = ?1",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?
            .query_row(params![digest], |row| {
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
            })
            .optional()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let Some((user, mut session)) = row else {
            return Ok(None);
        };

        let now = Utc::now();
        if let Some(ref exp) = session.expires_at
            && let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(exp)
            && parsed < now
        {
            let _ = conn.execute(
                "DELETE FROM auth_sessions WHERE id = ?1",
                params![session.id],
            );
            return Ok(None);
        }

        let debounce = Duration::seconds(Self::LAST_USED_DEBOUNCE_SECONDS);
        let stale = match session
            .last_used_at
            .as_deref()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        {
            Some(last_used) => now.signed_duration_since(last_used) > debounce,
            None => true,
        };
        if stale {
            let now_str = now.to_rfc3339();
            let _ = conn.execute(
                "UPDATE auth_sessions SET last_used_at = ?1 WHERE id = ?2",
                params![now_str, session.id],
            );
            session.last_used_at = Some(now_str);
        }

        Ok(Some((user, session)))
    }

    /// Deletes auth sessions whose `expires_at` has passed. Returns the number
    /// of removed rows.
    pub fn prune_expired_sessions(&self) -> Result<usize> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("global db mutex poisoned");
        // expires_at is always written by create_auth_session as RFC 3339 UTC,
        // so the lexicographic comparison is chronological.
        conn.execute(
            "DELETE FROM auth_sessions WHERE expires_at IS NOT NULL AND expires_at <= ?1",
            params![now],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    /// Flushes the WAL back into the main database (bounded, non-blocking) and
    /// refreshes the query planner statistics.
    pub fn checkpoint_wal_passive(&self) -> Result<()> {
        let conn = self.conn.lock().expect("global db mutex poisoned");
        conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE); PRAGMA optimize;")
            .map_err(|e| ZhermexError::Storage(e.to_string()))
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
                "SELECT id, owner_user_id, slug, display_name, enabled, created_at, avatar_json
                 FROM profiles WHERE owner_user_id = ?1 ORDER BY created_at ASC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(params![user_id], profile_from_row)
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
                "SELECT id, owner_user_id, slug, display_name, enabled, created_at, avatar_json
                 FROM profiles ORDER BY created_at ASC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map([], profile_from_row)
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
            "SELECT id, owner_user_id, slug, display_name, enabled, created_at, avatar_json
             FROM profiles
             WHERE owner_user_id = ?1 AND (id = ?2 OR slug = ?2)",
            params![user_id, id_or_slug],
            profile_from_row,
        )
        .optional()
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    pub fn create_profile(
        &self,
        owner_user_id: &str,
        slug: &str,
        display_name: &str,
        avatar: Option<&ProfileAvatar>,
    ) -> Result<ProfileRecord> {
        validate_slug(slug)?;
        if let Some(avatar) = avatar {
            avatar.validate()?;
        }
        let id = Uuid::now_v7().to_string();
        let now = Utc::now().to_rfc3339();
        let avatar_json = avatar.and_then(|a| serde_json::to_string(a).ok());
        let conn = self.conn.lock().expect("global db mutex poisoned");
        conn.execute(
            "INSERT INTO profiles (id, owner_user_id, slug, display_name, enabled, created_at, avatar_json)
             VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6)",
            params![id, owner_user_id, slug, display_name, now, avatar_json],
        )
        .map_err(|e| map_unique_err(e, "profile slug already exists"))?;

        Ok(ProfileRecord {
            id,
            owner_user_id: owner_user_id.to_string(),
            slug: slug.to_string(),
            display_name: display_name.to_string(),
            enabled: true,
            created_at: now,
            avatar: avatar.cloned(),
        })
    }

    pub fn set_password_for_username(&self, username: &str, password: &str) -> Result<bool> {
        let hash = hash_password(password)?;
        let conn = self.conn.lock().expect("global db mutex poisoned");
        let changed = conn
            .execute(
                "UPDATE users SET password_hash = ?1 WHERE username = ?2",
                params![hash, username.trim()],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(changed > 0)
    }

    /// Update a profile's mutable fields (display_name and/or avatar). The
    /// slug is immutable. `avatar`: absent = unchanged, `null` = reset to the
    /// auto-derived avatar, object = set. Returns the updated record.
    pub fn update_profile_for_user(
        &self,
        owner_user_id: &str,
        slug: &str,
        display_name: Option<&str>,
        avatar: Option<Option<&ProfileAvatar>>,
    ) -> Result<Option<ProfileRecord>> {
        let (display_name, avatar) = {
            let conn = self.conn.lock().expect("global db mutex poisoned");
            let current: Option<(String, Option<String>)> = conn
                .query_row(
                    "SELECT display_name, avatar_json FROM profiles
                     WHERE owner_user_id = ?1 AND slug = ?2",
                    params![owner_user_id, slug],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            let Some((current_name, current_json)) = current else {
                return Ok(None);
            };
            let name = match display_name {
                Some(name) => {
                    let name = name.trim();
                    if name.is_empty() {
                        return Err(ZhermexError::Validation(
                            "display_name cannot be empty".to_string(),
                        ));
                    }
                    name.to_string()
                }
                None => current_name,
            };
            let json = match avatar {
                None => current_json,
                Some(None) => None,
                Some(Some(avatar)) => {
                    avatar.validate()?;
                    serde_json::to_string(avatar).ok().filter(|s| !s.is_empty())
                }
            };
            (name, json)
        };

        {
            let conn = self.conn.lock().expect("global db mutex poisoned");
            let updated = conn
                .execute(
                    "UPDATE profiles SET display_name = ?1, avatar_json = ?2
                     WHERE owner_user_id = ?3 AND slug = ?4",
                    params![display_name, avatar, owner_user_id, slug],
                )
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;
            if updated == 0 {
                return Ok(None);
            }
        }
        self.get_profile_for_user(owner_user_id, slug)
    }

    pub fn get_profile_by_slug(&self, slug: &str) -> Result<Option<ProfileRecord>> {
        let conn = self.conn.lock().expect("global db mutex poisoned");
        conn.query_row(
            "SELECT id, owner_user_id, slug, display_name, enabled, created_at, avatar_json
             FROM profiles
             WHERE slug = ?1",
            params![slug],
            profile_from_row,
        )
        .optional()
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    /// Registers or updates an iOS APNs device token for `user_id`.
    /// Because a physical device token is unique per app install, re-registering
    /// under another user transfers ownership cleanly.
    pub fn upsert_apns_device(
        &self,
        user_id: &str,
        device_token: &str,
        environment: ApnsEnvironment,
        push_to_start_token: Option<&str>,
        label: Option<&str>,
    ) -> Result<ApnsDeviceRecord> {
        let token = normalize_apns_hex_token(device_token, "device_token", 32, 256)?;
        let push_to_start = match push_to_start_token {
            Some(raw) if !raw.trim().is_empty() => Some(normalize_apns_hex_token(
                raw,
                "push_to_start_token",
                32,
                512,
            )?),
            _ => None,
        };
        let label = label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(64).collect::<String>())
            .unwrap_or_else(|| "iPhone".to_string());

        let id = Uuid::now_v7().to_string();
        let now = Utc::now().to_rfc3339();
        let env_str = environment.as_str();

        let conn = self.conn.lock().expect("global db mutex poisoned");
        conn.execute(
            "INSERT INTO apns_devices (id, user_id, device_token, environment, push_to_start_token, label, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(device_token) DO UPDATE SET
                user_id = excluded.user_id,
                environment = excluded.environment,
                push_to_start_token = COALESCE(excluded.push_to_start_token, apns_devices.push_to_start_token),
                label = excluded.label,
                updated_at = excluded.updated_at",
            params![id, user_id, token, env_str, push_to_start, label, now, now],
        )
        .map_err(|e| ZhermexError::Storage(format!("failed to register apns device: {e}")))?;

        conn.query_row(
            "SELECT id, user_id, device_token, environment, push_to_start_token, label, created_at, updated_at
             FROM apns_devices WHERE device_token = ?1",
            params![token],
            apns_device_from_row,
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    pub fn list_apns_devices_for_user(&self, user_id: &str) -> Result<Vec<ApnsDeviceRecord>> {
        let conn = self.conn.lock().expect("global db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT id, user_id, device_token, environment, push_to_start_token, label, created_at, updated_at
                 FROM apns_devices
                 WHERE user_id = ?1
                 ORDER BY updated_at DESC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![user_id], apns_device_from_row)
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| ZhermexError::Storage(e.to_string()))
    }

    /// Removes an APNs device owned by `user_id`, matched by `device_token` (case-insensitive) or `id`.
    pub fn delete_apns_device_for_user(&self, user_id: &str, token_or_id: &str) -> Result<bool> {
        let key = token_or_id.trim();
        if key.is_empty() {
            return Ok(false);
        }
        let lower = key.to_ascii_lowercase();
        let conn = self.conn.lock().expect("global db mutex poisoned");
        let deleted = conn
            .execute(
                "DELETE FROM apns_devices WHERE user_id = ?1 AND (device_token = ?2 OR id = ?3)",
                params![user_id, lower, key],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(deleted > 0)
    }

    /// Removes a stale/unregistered APNs device token (e.g. after APNs returns 410 Unregistered).
    pub fn delete_apns_device_by_token(&self, device_token: &str) -> Result<bool> {
        let lower = device_token.trim().to_ascii_lowercase();
        if lower.is_empty() {
            return Ok(false);
        }
        let conn = self.conn.lock().expect("global db mutex poisoned");
        let deleted = conn
            .execute(
                "DELETE FROM apns_devices WHERE device_token = ?1",
                params![lower],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(deleted > 0)
    }
}

fn normalize_apns_hex_token(
    raw: &str,
    field: &str,
    min_len: usize,
    max_len: usize,
) -> Result<String> {
    let normalized: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if normalized.len() < min_len
        || normalized.len() > max_len
        || !normalized.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(ZhermexError::Validation(format!(
            "{field} must be a {min_len}-{max_len} character hex string"
        )));
    }
    Ok(normalized)
}

fn apns_device_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ApnsDeviceRecord> {
    let env_raw: String = row.get(3)?;
    Ok(ApnsDeviceRecord {
        id: row.get(0)?,
        user_id: row.get(1)?,
        device_token: row.get(2)?,
        environment: ApnsEnvironment::from_str(&env_raw),
        push_to_start_token: row.get(4)?,
        label: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

fn profile_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProfileRecord> {
    let enabled_int: i64 = row.get(4)?;
    let avatar_json: Option<String> = row.get(6)?;
    Ok(ProfileRecord {
        id: row.get(0)?,
        owner_user_id: row.get(1)?,
        slug: row.get(2)?,
        display_name: row.get(3)?,
        enabled: enabled_int != 0,
        created_at: row.get(5)?,
        avatar: avatar_json.and_then(|json| serde_json::from_str(&json).ok()),
    })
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

    #[test]
    fn profile_avatar_roundtrip_and_validation() {
        let dir = tempdir().unwrap();
        let store = GlobalStore::open(&dir.path().join("global.db")).unwrap();
        let (user, _) = store
            .create_user_with_default_profile(
                "u",
                "secret123",
                UserRole::User,
                "default",
                "Default",
            )
            .unwrap();

        let avatar = ProfileAvatar {
            bot: "cat".to_string(),
            color: Some("#ff5c8a".to_string()),
            shading: Some("plastic".to_string()),
            hat: Some("beret".to_string()),
            glasses: Some("shades".to_string()),
            headphones: Some(true),
            bow_tie: Some(true),
            face: Some("mouth".to_string()),
        };
        let profile = store
            .create_profile(&user.id, "work", "Work", Some(&avatar))
            .unwrap();
        assert_eq!(profile.avatar.as_ref(), Some(&avatar));

        // Read back through the row mapping.
        let listed = store.list_profiles_for_user(&user.id).unwrap();
        let stored = listed.iter().find(|p| p.slug == "work").unwrap();
        assert_eq!(stored.avatar.as_ref(), Some(&avatar));
        assert!(
            store.list_profiles_for_user(&user.id).unwrap()[0]
                .avatar
                .is_none()
        );

        // Invalid values are rejected.
        let mut bad = avatar.clone();
        bad.bot = "not-a-bot".to_string();
        assert!(
            store
                .create_profile(&user.id, "x1", "X", Some(&bad))
                .is_err()
        );
        let mut bad = avatar.clone();
        bad.color = Some("red".to_string());
        assert!(
            store
                .create_profile(&user.id, "x2", "X", Some(&bad))
                .is_err()
        );
        let mut bad = avatar;
        bad.hat = Some("top-hat".to_string());
        assert!(
            store
                .create_profile(&user.id, "x3", "X", Some(&bad))
                .is_err()
        );
    }

    #[test]
    fn set_password_updates_the_hash() {
        let dir = tempdir().unwrap();
        let store = GlobalStore::open(&dir.path().join("global.db")).unwrap();
        store
            .create_user_with_default_profile("u", "old-secret", UserRole::User, "default", "D")
            .unwrap();

        assert!(
            !store
                .set_password_for_username("nobody", "nope123")
                .unwrap()
        );
        assert!(store.set_password_for_username("u", "new-secret").unwrap());

        assert!(store.authenticate("u", "new-secret").is_ok());
        assert!(store.authenticate("u", "old-secret").is_err());
    }

    #[test]
    fn update_profile_edits_everything_but_the_slug() {
        let dir = tempdir().unwrap();
        let store = GlobalStore::open(&dir.path().join("global.db")).unwrap();
        let (user, _) = store
            .create_user_with_default_profile(
                "u",
                "secret123",
                UserRole::User,
                "default",
                "Default",
            )
            .unwrap();
        let avatar = ProfileAvatar {
            bot: "cat".to_string(),
            ..Default::default()
        };

        // Absent fields keep the current values.
        let renamed = store
            .update_profile_for_user(&user.id, "default", Some("Renamed"), None)
            .unwrap()
            .unwrap();
        assert_eq!(renamed.display_name, "Renamed");
        assert!(renamed.avatar.is_none());

        // Setting an avatar.
        let with_avatar = store
            .update_profile_for_user(&user.id, "default", None, Some(Some(&avatar)))
            .unwrap()
            .unwrap();
        assert_eq!(with_avatar.avatar.as_ref(), Some(&avatar));
        assert_eq!(with_avatar.display_name, "Renamed");

        // Resetting the avatar to auto (null).
        let reset = store
            .update_profile_for_user(&user.id, "default", None, Some(None))
            .unwrap()
            .unwrap();
        assert!(reset.avatar.is_none());

        // Empty display name is rejected; unknown slug and other owners are 404s.
        assert!(
            store
                .update_profile_for_user(&user.id, "default", Some("   "), None)
                .is_err()
        );
        assert!(
            store
                .update_profile_for_user(&user.id, "missing", Some("X"), None)
                .unwrap()
                .is_none()
        );

        let (other, _) = store
            .create_user_with_default_profile("v", "secret456", UserRole::User, "other", "Other")
            .unwrap();
        assert!(
            store
                .update_profile_for_user(&other.id, "default", Some("Hijack"), None)
                .unwrap()
                .is_none()
        );
    }

    fn last_used_at_of(store: &GlobalStore, id: &str) -> Option<String> {
        let conn = store.conn.lock().unwrap();
        conn.query_row(
            "SELECT last_used_at FROM auth_sessions WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .unwrap()
    }

    fn set_last_used_at(store: &GlobalStore, id: &str, value: Option<&str>) {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "UPDATE auth_sessions SET last_used_at = ?1 WHERE id = ?2",
            params![value, id],
        )
        .unwrap();
    }

    #[test]
    fn validate_auth_session_debounces_last_used_at_writes() {
        let dir = tempdir().unwrap();
        let store = GlobalStore::open(&dir.path().join("global.db")).unwrap();
        let (user, _) = store
            .create_user_with_default_profile("u", "secret123", UserRole::User, "default", "D")
            .unwrap();
        let (rec, raw) = store.create_auth_session(&user.id, "web", Some(1)).unwrap();

        // First use always stamps last_used_at.
        let (_, session) = store.validate_auth_session(&raw).unwrap().unwrap();
        let first = session.last_used_at.expect("stamped on first use");
        assert_eq!(
            last_used_at_of(&store, &rec.id).as_deref(),
            Some(first.as_str())
        );

        // A recent stamp is not rewritten.
        set_last_used_at(&store, &rec.id, Some(&first));
        let before = last_used_at_of(&store, &rec.id);
        store.validate_auth_session(&raw).unwrap().unwrap();
        assert_eq!(last_used_at_of(&store, &rec.id), before);

        // A stamp older than the debounce window is refreshed.
        let stale = (Utc::now() - Duration::seconds(600)).to_rfc3339();
        set_last_used_at(&store, &rec.id, Some(&stale));
        store.validate_auth_session(&raw).unwrap().unwrap();
        let refreshed = last_used_at_of(&store, &rec.id).unwrap();
        assert_ne!(refreshed, stale);

        // NULL is stamped.
        set_last_used_at(&store, &rec.id, None);
        store.validate_auth_session(&raw).unwrap().unwrap();
        assert!(last_used_at_of(&store, &rec.id).is_some());
    }

    #[test]
    fn prune_expired_sessions_removes_only_expired_rows() {
        let dir = tempdir().unwrap();
        let store = GlobalStore::open(&dir.path().join("global.db")).unwrap();
        let (user, _) = store
            .create_user_with_default_profile("u", "secret123", UserRole::User, "default", "D")
            .unwrap();
        let (live, live_raw) = store
            .create_auth_session(&user.id, "web", Some(30))
            .unwrap();
        let (expired, expired_raw) = store
            .create_auth_session(&user.id, "web", Some(30))
            .unwrap();
        let (forever, _) = store.create_auth_session(&user.id, "api", None).unwrap();
        let (live_id, expired_id, forever_id) = (live.id, expired.id, forever.id);

        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE auth_sessions SET expires_at = '2020-01-01T00:00:00+00:00' WHERE id = ?1",
                params![expired_id],
            )
            .unwrap();
        }

        assert_eq!(store.prune_expired_sessions().unwrap(), 1);
        assert!(store.validate_auth_session(&live_raw).unwrap().is_some());
        assert!(store.validate_auth_session(&expired_raw).unwrap().is_none());
        let remaining: Vec<String> = store
            .list_auth_sessions(&user.id)
            .unwrap()
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert!(remaining.contains(&live_id));
        assert!(remaining.contains(&forever_id));
        assert!(!remaining.contains(&expired_id));
    }

    #[test]
    fn checkpoint_wal_passive_runs() {
        let dir = tempdir().unwrap();
        let store = GlobalStore::open(&dir.path().join("global.db")).unwrap();
        assert_eq!(store.prune_expired_sessions().unwrap(), 0);
        store.checkpoint_wal_passive().unwrap();
    }

    #[test]
    fn apns_devices_upsert_list_transfer_and_delete() {
        let dir = tempdir().unwrap();
        let store = GlobalStore::open(&dir.path().join("global.db")).unwrap();
        let (alice, alice_prof) = store
            .create_user_with_default_profile("alice", "secret123", UserRole::Admin, "alice", "A")
            .unwrap();
        let (bob, _) = store
            .create_user_with_default_profile("bob", "secret123", UserRole::User, "bob", "B")
            .unwrap();

        assert_eq!(
            store
                .get_profile_by_slug(&alice_prof.slug)
                .unwrap()
                .unwrap()
                .owner_user_id,
            alice.id
        );

        let token = "A1B2C3D4E5F60718293A4B5C6D7E8F90A1B2C3D4E5F60718293A4B5C6D7E8F90";
        let pts = "00112233445566778899AABBCCDDEEFF00112233445566778899AABBCCDDEEFF";

        // Reject malformed tokens.
        assert!(
            store
                .upsert_apns_device(&alice.id, "not-hex!", ApnsEnvironment::Sandbox, None, None)
                .is_err()
        );

        let rec = store
            .upsert_apns_device(
                &alice.id,
                token,
                ApnsEnvironment::Sandbox,
                Some(pts),
                Some("Alice iPhone"),
            )
            .unwrap();
        assert_eq!(rec.device_token, token.to_ascii_lowercase());
        assert_eq!(rec.environment, ApnsEnvironment::Sandbox);
        assert_eq!(
            rec.push_to_start_token.as_deref(),
            Some(pts.to_ascii_lowercase().as_str())
        );
        assert_eq!(rec.label, "Alice iPhone");

        // Re-registering without push_to_start preserves the existing push_to_start_token.
        let updated = store
            .upsert_apns_device(
                &alice.id,
                token,
                ApnsEnvironment::Production,
                None,
                Some("Alice iPhone 16"),
            )
            .unwrap();
        assert_eq!(updated.id, rec.id);
        assert_eq!(updated.environment, ApnsEnvironment::Production);
        assert_eq!(updated.push_to_start_token, rec.push_to_start_token);
        assert_eq!(updated.label, "Alice iPhone 16");

        // Bob cannot delete Alice's device.
        assert!(!store.delete_apns_device_for_user(&bob.id, token).unwrap());
        assert_eq!(
            store.list_apns_devices_for_user(&alice.id).unwrap().len(),
            1
        );

        // Logging in as Bob on the same physical device transfers ownership cleanly.
        let transferred = store
            .upsert_apns_device(
                &bob.id,
                token,
                ApnsEnvironment::Sandbox,
                None,
                Some("Bob iPhone"),
            )
            .unwrap();
        assert_eq!(transferred.user_id, bob.id);
        assert!(
            store
                .list_apns_devices_for_user(&alice.id)
                .unwrap()
                .is_empty()
        );
        assert_eq!(store.list_apns_devices_for_user(&bob.id).unwrap().len(), 1);

        // Delete by user & token works.
        assert!(store.delete_apns_device_for_user(&bob.id, token).unwrap());
        assert!(
            store
                .list_apns_devices_for_user(&bob.id)
                .unwrap()
                .is_empty()
        );

        // Delete by token (410 cleanup) works across users.
        store
            .upsert_apns_device(&alice.id, token, ApnsEnvironment::Production, None, None)
            .unwrap();
        assert!(store.delete_apns_device_by_token(token).unwrap());
        assert!(
            store
                .list_apns_devices_for_user(&alice.id)
                .unwrap()
                .is_empty()
        );
    }
}
