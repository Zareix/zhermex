use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use async_trait::async_trait;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::error::{Result, ZhermexError};

/// Maximum total `request_secret` calls allowed within a single run.
pub const MAX_SECRET_REQUESTS_PER_RUN: usize = 10;

/// Maximum concurrent pending `request_secret` prompts per run.
pub const MAX_CONCURRENT_SECRET_REQUESTS: usize = 3;

/// Metadata for a stored secret (never includes the plaintext value).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct SecretMetadata {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

/// Pluggable persistent secret store (`builtin` SQLite+AEAD or `openbao` KV v2).
#[async_trait]
pub trait SecretProvider: Send + Sync {
    fn kind(&self) -> &'static str;
    async fn list(&self) -> Result<Vec<SecretMetadata>>;
    async fn get(&self, name: &str) -> Result<Option<String>>;
    async fn set(&self, name: &str, value: &str, description: Option<&str>) -> Result<()>;
    async fn update_description(&self, name: &str, description: Option<&str>) -> Result<bool>;
    async fn delete(&self, name: &str) -> Result<bool>;
}

/// Filters secret metadata case-insensitively across `name` and `description`.
/// All whitespace-separated query tokens must match at least one field.
pub fn filter_secrets_by_query(items: Vec<SecretMetadata>, query: &str) -> Vec<SecretMetadata> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return items;
    }
    items
        .into_iter()
        .filter(|item| {
            let name_lc = item.name.to_ascii_lowercase();
            let desc_lc = item
                .description
                .as_deref()
                .unwrap_or("")
                .to_ascii_lowercase();
            tokens
                .iter()
                .all(|tok| name_lc.contains(tok) || desc_lc.contains(tok))
        })
        .collect()
}

/// Validates a persistent secret key name (no path traversal or whitespace).
pub fn validate_secret_name(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err(ZhermexError::Validation(
            "secret name must be 1..=128 characters".to_string(),
        ));
    }
    if trimmed.starts_with('.') || trimmed.ends_with('.') || trimmed.contains("..") {
        return Err(ZhermexError::Validation(format!(
            "invalid secret name '{trimmed}': must not contain '..' or leading/trailing '.'"
        )));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err(ZhermexError::Validation(format!(
            "invalid secret name '{trimmed}': only ASCII letters, digits, '_', '-', '.' are allowed"
        )));
    }
    Ok(trimmed.to_string())
}

/// Returns `true` for reserved env variable names that secrets must not shadow
/// (`ZHERMEX_*` is reserved for Zhermex global config; loader/shell vars are protected).
pub fn is_reserved_env_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper.starts_with("ZHERMEX_")
        || upper.starts_with("LD_")
        || upper.starts_with("DYLD_")
        || matches!(upper.as_str(), "PATH" | "IFS" | "HOME" | "SHELL" | "USER")
}

/// Validates an environment-variable name for `request_secret` / `secret_manage(load)`
/// (`[A-Za-z_][A-Za-z0-9_]*`, no forced prefix or case, rejects reserved `ZHERMEX_*` and system vars).
pub fn validate_env_secret_name(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(ZhermexError::Validation(
            "secret env name must be 1..=64 characters".to_string(),
        ));
    }
    let bytes = trimmed.as_bytes();
    if !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_')
        || !bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
    {
        return Err(ZhermexError::Validation(format!(
            "invalid secret env name '{trimmed}': must match [A-Za-z_][A-Za-z0-9_]*"
        )));
    }
    if is_reserved_env_name(trimmed) {
        return Err(ZhermexError::Validation(format!(
            "reserved env name '{trimmed}': ZHERMEX_* is reserved for Zhermex global configuration and system variables cannot be overwritten"
        )));
    }
    Ok(trimmed.to_string())
}

/// Maps a secret name (e.g. `WIFI_PASSWORD`, `github_token`, or `prod.api-key`) to a valid
/// shell environment variable name without adding any prefix (`WIFI_PASSWORD`, `github_token`, `prod_api_key`).
pub fn secret_env_var_name(name: &str) -> String {
    let mut normalized = String::with_capacity(name.len());
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            normalized.push(ch);
        } else {
            normalized.push('_');
        }
    }
    if normalized
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_digit)
    {
        normalized.insert(0, '_');
    }
    normalized
}

/// Replaces any known secret values (length >= 4) in `text` with
/// `[REDACTED:<ENV_VAR_NAME>]` so tool stdout/stderr/errors never leak them.
pub fn redact_text_with_secrets(text: &str, env_vars: &[(String, String)]) -> String {
    if text.is_empty() || env_vars.is_empty() {
        return text.to_string();
    }
    let mut pairs: Vec<(&str, &str)> = env_vars
        .iter()
        .filter(|(_, val)| val.len() >= 4)
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    if pairs.is_empty() {
        return text.to_string();
    }
    // Longest values first so overlapping substrings cannot leak fragments.
    pairs.sort_by_key(|a| std::cmp::Reverse(a.1.len()));

    let mut out = text.to_string();
    for (env_name, val) in pairs {
        if out.contains(val) {
            out = out.replace(val, &format!("[REDACTED:{env_name}]"));
        }
    }
    out
}

/// Metadata of a pending `request_secret` prompt (safe for SSE, logs, and API responses).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct PendingSecretRequest {
    pub request_id: String,
    pub label: String,
    pub description: String,
    pub name: String,
    pub created_at: String,
}

/// Terminal state of a `request_secret` prompt.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SecretResolutionStatus {
    Provided,
    Cancelled,
    Timeout,
}

impl SecretResolutionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Provided => "provided",
            Self::Cancelled => "cancelled",
            Self::Timeout => "timeout",
        }
    }
}

struct PendingEntry {
    meta: PendingSecretRequest,
    tx: oneshot::Sender<bool>,
}

#[derive(Default)]
struct BrokerInner {
    pending: HashMap<String, PendingEntry>,
    /// Keyed by runtime env var name (e.g. `WIFI_PASSWORD`, `github_token`).
    resolved: BTreeMap<String, String>,
    total_requests: usize,
    wiped: bool,
}

/// Run-scoped in-memory broker holding pending `request_secret` prompts and
/// resolved runtime secret values for one active run. Never persisted; wiped on
/// run completion, failure, cancellation, or drop.
#[derive(Default)]
pub struct RunSecretBroker {
    inner: Mutex<BrokerInner>,
}

impl RunSecretBroker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a new pending user prompt and returns its metadata plus the
    /// oneshot receiver (`true` = provided, `false` = cancelled).
    pub fn begin_request(
        &self,
        label: String,
        description: String,
        name: String,
    ) -> Result<(PendingSecretRequest, oneshot::Receiver<bool>)> {
        let mut guard = self.inner.lock().expect("secret broker mutex poisoned");
        if guard.wiped {
            return Err(ZhermexError::Tool(
                "secret broker has already been closed for this run".to_string(),
            ));
        }
        if guard.total_requests >= MAX_SECRET_REQUESTS_PER_RUN {
            return Err(ZhermexError::Validation(format!(
                "secret request limit reached ({MAX_SECRET_REQUESTS_PER_RUN} per run)"
            )));
        }
        if guard.pending.len() >= MAX_CONCURRENT_SECRET_REQUESTS {
            return Err(ZhermexError::Validation(format!(
                "too many concurrent secret requests (max {MAX_CONCURRENT_SECRET_REQUESTS})"
            )));
        }

        let request_id = format!("sec_{}", Uuid::new_v4().simple());
        let meta = PendingSecretRequest {
            request_id: request_id.clone(),
            label,
            description,
            name,
            created_at: Utc::now().to_rfc3339(),
        };
        let (tx, rx) = oneshot::channel();
        guard.total_requests += 1;
        guard.pending.insert(
            request_id,
            PendingEntry {
                meta: meta.clone(),
                tx,
            },
        );
        Ok((meta, rx))
    }

    /// Delivers a user-supplied secret value for a pending request.
    /// Stores the secret in memory under its requested env var name and wakes the waiting tool.
    pub fn provide(&self, request_id: &str, value: String) -> Result<PendingSecretRequest> {
        if value.is_empty() {
            return Err(ZhermexError::Validation(
                "secret value must not be empty".to_string(),
            ));
        }
        let mut guard = self.inner.lock().expect("secret broker mutex poisoned");
        if guard.wiped {
            return Err(ZhermexError::NotFound(format!(
                "secret request '{request_id}' is no longer active"
            )));
        }
        let entry = guard.pending.remove(request_id).ok_or_else(|| {
            ZhermexError::NotFound(format!("pending secret request '{request_id}' not found"))
        })?;
        let env_key = secret_env_var_name(&entry.meta.name);
        guard.resolved.insert(env_key, value);
        let _ = entry.tx.send(true);
        Ok(entry.meta)
    }

    /// Cancels a pending secret request initiated by the user.
    pub fn cancel_request(&self, request_id: &str) -> Result<PendingSecretRequest> {
        let mut guard = self.inner.lock().expect("secret broker mutex poisoned");
        let entry = guard.pending.remove(request_id).ok_or_else(|| {
            ZhermexError::NotFound(format!("pending secret request '{request_id}' not found"))
        })?;
        let _ = entry.tx.send(false);
        Ok(entry.meta)
    }

    /// Removes a pending request on timeout or run cancellation without erroring
    /// if it was already resolved.
    pub fn finish_pending(&self, request_id: &str) -> Option<PendingSecretRequest> {
        let mut guard = self.inner.lock().expect("secret broker mutex poisoned");
        guard.pending.remove(request_id).map(|e| e.meta)
    }

    /// Injects a secret loaded from a persistent `SecretProvider` into this run's
    /// environment under its normalized env var name. Returns the exposed env var name.
    pub fn inject_resolved(&self, name: &str, value: String) -> String {
        let env_key = secret_env_var_name(name);
        let mut guard = self.inner.lock().expect("secret broker mutex poisoned");
        if !guard.wiped {
            guard.resolved.insert(env_key.clone(), value);
        }
        env_key
    }

    /// Reads a resolved runtime secret by its env var name
    /// (used server-side to persist a `request_secret` value into a vault without exposing it to the LLM).
    pub fn get_resolved(&self, name: &str) -> Option<String> {
        let env_key = secret_env_var_name(name);
        let guard = self.inner.lock().expect("secret broker mutex poisoned");
        guard.resolved.get(&env_key).cloned()
    }

    /// Snapshot of currently pending secret prompts (safe metadata only).
    pub fn list_pending(&self) -> Vec<PendingSecretRequest> {
        let guard = self.inner.lock().expect("secret broker mutex poisoned");
        let mut list: Vec<PendingSecretRequest> =
            guard.pending.values().map(|e| e.meta.clone()).collect();
        list.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        list
    }

    /// Snapshot of `(ENV_NAME, value)` pairs for subprocess injection.
    pub fn env_vars(&self) -> Vec<(String, String)> {
        let guard = self.inner.lock().expect("secret broker mutex poisoned");
        guard
            .resolved
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// Redacts all resolved runtime secret values from `text`.
    pub fn redact_output(&self, text: &str) -> String {
        let pairs = self.env_vars();
        redact_text_with_secrets(text, &pairs)
    }

    /// Cancels every pending prompt and zeroes all secret bytes in memory.
    pub fn wipe(&self) {
        let mut guard = self.inner.lock().expect("secret broker mutex poisoned");
        guard.wiped = true;
        for (_, entry) in guard.pending.drain() {
            let _ = entry.tx.send(false);
        }
        for (_, mut val) in std::mem::take(&mut guard.resolved) {
            // Overwrite heap buffer before releasing it.
            // SAFETY: replacing bytes with ASCII NUL preserves valid UTF-8.
            unsafe {
                for b in val.as_bytes_mut() {
                    std::ptr::write_volatile(b, 0);
                }
            }
            val.clear();
        }
    }
}

impl Drop for RunSecretBroker {
    fn drop(&mut self) {
        self.wipe();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_secret_names_and_maps_env_vars() {
        assert_eq!(
            validate_secret_name("github_token").unwrap(),
            "github_token"
        );
        assert_eq!(
            validate_secret_name("prod.api-key").unwrap(),
            "prod.api-key"
        );
        assert!(validate_secret_name("").is_err());
        assert!(validate_secret_name("../escape").is_err());
        assert!(validate_secret_name("a/b").is_err());
        assert!(validate_secret_name("has space").is_err());

        assert_eq!(
            validate_env_secret_name("wifi_password").unwrap(),
            "wifi_password"
        );
        assert_eq!(
            validate_env_secret_name("WIFI_PASSWORD").unwrap(),
            "WIFI_PASSWORD"
        );
        assert!(validate_env_secret_name("123bad").is_err());
        assert!(validate_env_secret_name("bad-name").is_err());
        assert!(validate_env_secret_name("ZHERMEX_HOME").is_err());
        assert!(validate_env_secret_name("zhermex_secrets_key").is_err());
        assert!(validate_env_secret_name("PATH").is_err());
        assert!(validate_env_secret_name("LD_PRELOAD").is_err());

        assert_eq!(secret_env_var_name("WIFI_PASSWORD"), "WIFI_PASSWORD");
        assert_eq!(secret_env_var_name("github.token-1"), "github_token_1");
        assert_eq!(secret_env_var_name("1password_key"), "_1password_key");
    }

    #[test]
    fn broker_lifecycle_rate_limits_and_wipe() {
        let broker = RunSecretBroker::new();
        let (meta, mut rx) = broker
            .begin_request(
                "Wi-Fi".to_string(),
                "Needed to connect".to_string(),
                "WIFI_PASSWORD".to_string(),
            )
            .unwrap();
        assert!(meta.request_id.starts_with("sec_"));
        assert_eq!(broker.list_pending().len(), 1);

        let provided = broker
            .provide(&meta.request_id, "super-secret-pass".to_string())
            .unwrap();
        assert_eq!(provided.name, "WIFI_PASSWORD");
        assert!(rx.try_recv().unwrap());
        assert!(broker.list_pending().is_empty());
        assert_eq!(
            broker.env_vars(),
            vec![("WIFI_PASSWORD".to_string(), "super-secret-pass".to_string())]
        );
        assert_eq!(
            broker.redact_output("leak: super-secret-pass!"),
            "leak: [REDACTED:WIFI_PASSWORD]!"
        );

        // Concurrent cap
        let mut ids = Vec::new();
        for i in 0..MAX_CONCURRENT_SECRET_REQUESTS {
            let (m, _r) = broker
                .begin_request(format!("L{i}"), "d".into(), format!("S_{i}"))
                .unwrap();
            ids.push(m.request_id);
        }
        assert!(
            broker
                .begin_request("Overflow".into(), "d".into(), "OVERFLOW".into())
                .is_err()
        );
        for id in ids {
            broker.cancel_request(&id).unwrap();
        }

        broker.wipe();
        assert!(broker.env_vars().is_empty());
        assert!(
            broker
                .begin_request("After".into(), "d".into(), "AFTER".into())
                .is_err()
        );
    }
}
