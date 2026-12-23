use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::RwLock;
use zhermex_core::config::{GlobalConfig, ProfileConfig};
use zhermex_core::profile::{HomeLayout, ProfileLayout};
use zhermex_core::traits::{Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};

/// Masks hardcoded literal secrets while keeping `${ENV_VAR}` placeholders readable.
pub fn redact_global_config(cfg: &GlobalConfig) -> GlobalConfig {
    let mut cloned = cfg.clone();
    for provider in cloned.providers.values_mut() {
        provider.api_key = redact_secret_value(&provider.api_key);
        for (k, v) in provider.default_headers.iter_mut() {
            if is_sensitive_header(k) {
                *v = redact_secret_value(v);
            }
        }
    }
    for notifier in cloned.notifiers.values_mut() {
        notifier.url = redact_secret_value(&notifier.url);
        for (k, v) in notifier.headers.iter_mut() {
            if is_sensitive_header(k) {
                *v = redact_secret_value(v);
            }
        }
        if let Some(apns) = notifier.apns.as_mut() {
            apns.private_key = redact_secret_value(&apns.private_key);
        }
    }
    for (k, v) in cloned.observability.otlp.headers.iter_mut() {
        if is_sensitive_header(k) {
            *v = redact_secret_value(v);
        }
    }
    cloned.integrations.t3_code.token = redact_secret_value(&cloned.integrations.t3_code.token);
    cloned.integrations.github.token = redact_secret_value(&cloned.integrations.github.token);
    cloned
}

fn is_sensitive_header(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("auth")
        || lower.contains("token")
        || lower.contains("key")
        || lower.contains("secret")
        || lower.contains("cookie")
}

fn redact_secret_value(val: &str) -> String {
    let trimmed = val.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") || trimmed.contains("${") {
        trimmed.to_string()
    } else {
        "***REDACTED***".to_string()
    }
}

/// Masks literal secrets in a profile config (`env` values, MCP secrets,
/// `tools.secrets` credentials, and sensitive HTTP headers).
pub fn redact_profile_config(cfg: &ProfileConfig) -> ProfileConfig {
    let mut cloned = cfg.clone();
    for value in cloned.env.values_mut() {
        *value = redact_secret_value(value);
    }
    for server in cloned.mcp_servers.values_mut() {
        for value in server.env.values_mut() {
            *value = redact_secret_value(value);
        }
        for (k, v) in server.headers.iter_mut() {
            if is_sensitive_header(k) {
                *v = redact_secret_value(v);
            }
        }
    }
    for (k, v) in cloned.tools.web_search.headers.iter_mut() {
        if is_sensitive_header(k) {
            *v = redact_secret_value(v);
        }
    }
    cloned.tools.secrets.token = redact_secret_value(&cloned.tools.secrets.token);
    if let Some(ref mut key) = cloned.tools.secrets.key {
        *key = redact_secret_value(key);
    }
    cloned
}

pub fn deep_merge(base: &mut Value, patch: Value) {
    match (base, patch) {
        (Value::Object(base_map), Value::Object(patch_map)) => {
            for (k, v) in patch_map {
                if v.is_null() {
                    base_map.remove(&k);
                } else if let Some(existing) = base_map.get_mut(&k) {
                    deep_merge(existing, v);
                } else {
                    base_map.insert(k, v);
                }
            }
        }
        (base_slot, patch_val) => {
            *base_slot = patch_val;
        }
    }
}

pub struct ConfigReadTool {
    home: HomeLayout,
    layout: ProfileLayout,
    global_cfg: Arc<RwLock<GlobalConfig>>,
}

impl ConfigReadTool {
    pub fn new(
        home: HomeLayout,
        layout: ProfileLayout,
        global_cfg: Arc<RwLock<GlobalConfig>>,
    ) -> Self {
        Self {
            home,
            layout,
            global_cfg,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ConfigScope {
    Profile,
    Global,
}

#[derive(Deserialize)]
struct ConfigReadArgs {
    scope: Option<ConfigScope>,
}

#[async_trait]
impl Tool for ConfigReadTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "config_read".to_string(),
            description: "Read the active profile's profile.yaml or global config.yaml (with literal secrets redacted; ${ENV_VAR} references preserved).".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "scope": { "type": "string", "enum": ["profile", "global"], "description": "Which config to read (default 'profile')" }
                }
            }),
        }
    }

    async fn execute(&self, _ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: ConfigReadArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid config_read args: {e}")))?;
        let scope = parsed.scope.unwrap_or(ConfigScope::Profile);

        match scope {
            ConfigScope::Profile => {
                let cfg = ProfileConfig::load_or_create(&self.layout.config_path())?;
                let redacted = redact_profile_config(&cfg);
                let yaml = serde_yaml_ng::to_string(&redacted)
                    .map_err(|e| ZhermexError::Config(e.to_string()))?;
                Ok(ToolOutput {
                    content: format!("# {}\n{yaml}", self.layout.config_path().display()),
                    is_error: false,
                })
            }
            ConfigScope::Global => {
                let cfg = self.global_cfg.read().await.clone();
                let redacted = redact_global_config(&cfg);
                let yaml = serde_yaml_ng::to_string(&redacted)
                    .map_err(|e| ZhermexError::Config(e.to_string()))?;
                Ok(ToolOutput {
                    content: format!("# {}\n{yaml}", self.home.config_path().display()),
                    is_error: false,
                })
            }
        }
    }
}

pub struct ConfigPatchTool {
    home: HomeLayout,
    layout: ProfileLayout,
    global_cfg: Arc<RwLock<GlobalConfig>>,
}

impl ConfigPatchTool {
    pub fn new(
        home: HomeLayout,
        layout: ProfileLayout,
        global_cfg: Arc<RwLock<GlobalConfig>>,
    ) -> Self {
        Self {
            home,
            layout,
            global_cfg,
        }
    }
}

#[derive(Deserialize)]
struct ConfigPatchArgs {
    scope: Option<ConfigScope>,
    patch: Value,
}

#[async_trait]
impl Tool for ConfigPatchTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "config_patch".to_string(),
            description: "Safely merge a JSON patch onto profile.yaml or global config.yaml, validate schema, create a timestamped backup in backups/, save atomically, and live-reload.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "scope": { "type": "string", "enum": ["profile", "global"], "description": "Target config (default 'profile')" },
                    "patch": { "type": "object", "description": "Deep-merge JSON patch object (set a key to null to remove it)" }
                },
                "required": ["patch"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: ConfigPatchArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid config_patch args: {e}")))?;
        let scope = parsed.scope.unwrap_or(ConfigScope::Profile);
        let scope_str = match scope {
            ConfigScope::Profile => "profile",
            ConfigScope::Global => "global",
        };

        let (before_val, after_val, backup_path, content) = match scope {
            ConfigScope::Profile => {
                let current = ProfileConfig::load_or_create(&self.layout.config_path())?;
                let before_val = serde_json::to_value(&current)
                    .map_err(|e| ZhermexError::Config(e.to_string()))?;
                let mut val = before_val.clone();
                deep_merge(&mut val, parsed.patch);
                let updated: ProfileConfig = match serde_json::from_value(val) {
                    Ok(c) => c,
                    Err(e) => {
                        return Ok(ToolOutput {
                            content: format!("Validation failed; profile.yaml unchanged: {e}"),
                            is_error: true,
                        });
                    }
                };
                let backup_path =
                    updated.save(&self.layout.config_path(), Some(&self.layout.backups_dir()))?;
                let after_val = serde_json::to_value(&updated)
                    .map_err(|e| ZhermexError::Config(e.to_string()))?;
                (
                    before_val,
                    after_val,
                    backup_path,
                    format!(
                        "Validated, backed up, and saved {}.",
                        self.layout.config_path().display()
                    ),
                )
            }
            ConfigScope::Global => {
                // Re-read from disk so manual edits made after startup are preserved.
                let disk_cfg = std::fs::read_to_string(self.home.config_path())
                    .ok()
                    .and_then(|raw| serde_yaml_ng::from_str::<GlobalConfig>(&raw).ok());
                let current = match disk_cfg {
                    Some(cfg) => cfg,
                    None => self.global_cfg.read().await.clone(),
                };
                let before_val = serde_json::to_value(&current)
                    .map_err(|e| ZhermexError::Config(e.to_string()))?;
                let mut val = before_val.clone();
                deep_merge(&mut val, parsed.patch);
                let updated: GlobalConfig = match serde_json::from_value(val) {
                    Ok(c) => c,
                    Err(e) => {
                        return Ok(ToolOutput {
                            content: format!("Validation failed; config.yaml unchanged: {e}"),
                            is_error: true,
                        });
                    }
                };
                let backup_path =
                    updated.save(&self.home.config_path(), Some(&self.home.backups_dir()))?;
                let after_val = serde_json::to_value(&updated)
                    .map_err(|e| ZhermexError::Config(e.to_string()))?;
                *self.global_cfg.write().await = updated;
                (
                    before_val,
                    after_val,
                    backup_path,
                    format!(
                        "Validated, backed up, saved, and reloaded {}.",
                        self.home.config_path().display()
                    ),
                )
            }
        };

        // Only changed key paths are logged — never config values.
        let changed_keys = zhermex_core::config::diff_json_keys(&before_val, &after_val).join(",");
        let backup_str = backup_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "-".to_string());
        let req_id = ctx.request_id.as_deref().unwrap_or("-");
        let run_id = ctx.run_id.as_deref().unwrap_or("-");
        let session_id = ctx.session_id.as_deref().unwrap_or("-");
        let user_id = ctx.user_id.as_deref().unwrap_or("-");
        tracing::info!(
            event = "config.patched",
            request_id = %req_id,
            run_id = %run_id,
            session_id = %session_id,
            profile = %ctx.profile_slug,
            user_id = %user_id,
            scope = scope_str,
            changed_keys = %changed_keys,
            backup_path = %backup_str,
            actor = "tool",
            "config.patched"
        );

        Ok(ToolOutput {
            content,
            is_error: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_notifier_urls_and_provider_headers() {
        let cfg: GlobalConfig = serde_yaml_ng::from_str(
            r#"
providers:
  p:
    kind: openai_compat
    base_url: https://example.com/v1
    api_key: sk-live-secret
    default_headers:
      X-Api-Key: sk-header-secret
      X-Title: Zhermex
notifiers:
  hook:
    kind: webhook
    url: "https://user:pass@example.com/a/very/long/hook/path"
    headers:
      Authorization: Bearer abc
  accent:
    kind: webhook
    url: "https://exemple.fr/ééééééééééééééééééééééééééééé"
  ios_literal:
    kind: apns
    apns:
      team_id: "KC74NH6SS8"
      key_id: "KEY1234567"
      bundle_id: "com.raphaelgc.zhermex"
      private_key: "-----BEGIN PRIVATE KEY-----\nSECRET\n-----END PRIVATE KEY-----"
  ios_env:
    kind: apns
    apns:
      team_id: "KC74NH6SS8"
      key_id: "${APNS_KEY_ID}"
      bundle_id: "com.raphaelgc.zhermex"
      private_key: "${APNS_PRIVATE_KEY}"
"#,
        )
        .unwrap();

        let redacted = redact_global_config(&cfg);
        assert_eq!(redacted.notifiers["hook"].url, "***REDACTED***");
        assert_eq!(redacted.notifiers["accent"].url, "***REDACTED***");
        assert_eq!(
            redacted.notifiers["ios_literal"]
                .apns
                .as_ref()
                .unwrap()
                .private_key,
            "***REDACTED***"
        );
        assert_eq!(
            redacted.notifiers["ios_env"]
                .apns
                .as_ref()
                .unwrap()
                .private_key,
            "${APNS_PRIVATE_KEY}"
        );
        assert_eq!(
            redacted.notifiers["hook"].headers["Authorization"],
            "***REDACTED***"
        );
        assert_eq!(redacted.providers["p"].api_key, "***REDACTED***");
        assert_eq!(
            redacted.providers["p"].default_headers["X-Api-Key"],
            "***REDACTED***"
        );
        assert_eq!(
            redacted.providers["p"].default_headers["X-Title"],
            "Zhermex"
        );
    }

    #[test]
    fn redacts_profile_env_and_sensitive_headers_but_keeps_placeholders() {
        let cfg: ProfileConfig = serde_yaml_ng::from_str(
            r#"
env:
  LITERAL: sk-literal
  PLACEHOLDER: ${FROM_ENV}
mcp_servers:
  http:
    transport: streamable_http
    url: https://example.com/mcp
    headers:
      Authorization: Bearer abc
      X-Trace: keep
tools:
  web_search:
    provider: http
    url: https://search.example.com?q=${QUERY}
    headers:
      X-Api-Key: sk-search
"#,
        )
        .unwrap();

        let redacted = redact_profile_config(&cfg);
        assert_eq!(redacted.env["LITERAL"], "***REDACTED***");
        assert_eq!(redacted.env["PLACEHOLDER"], "${FROM_ENV}");
        assert_eq!(
            redacted.mcp_servers["http"].headers["Authorization"],
            "***REDACTED***"
        );
        assert_eq!(redacted.mcp_servers["http"].headers["X-Trace"], "keep");
        assert_eq!(
            redacted.tools.web_search.headers["X-Api-Key"],
            "***REDACTED***"
        );
    }
}
