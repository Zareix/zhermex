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
    }
    for notifier in cloned.notifiers.values_mut() {
        if !notifier.url.contains("${") && notifier.url.len() > 24 {
            notifier.url = format!("{}***", &notifier.url[..16]);
        }
        for (k, v) in notifier.headers.iter_mut() {
            if is_sensitive_header(k) {
                *v = redact_secret_value(v);
            }
        }
    }
    for (k, v) in cloned.observability.otlp.headers.iter_mut() {
        if is_sensitive_header(k) {
            *v = redact_secret_value(v);
        }
    }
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
                let yaml = serde_yaml_ng::to_string(&cfg)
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

    async fn execute(&self, _ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: ConfigPatchArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid config_patch args: {e}")))?;
        let scope = parsed.scope.unwrap_or(ConfigScope::Profile);

        match scope {
            ConfigScope::Profile => {
                let current = ProfileConfig::load_or_create(&self.layout.config_path())?;
                let mut val = serde_json::to_value(&current)
                    .map_err(|e| ZhermexError::Config(e.to_string()))?;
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
                updated.save(&self.layout.config_path(), Some(&self.layout.backups_dir()))?;
                Ok(ToolOutput {
                    content: format!(
                        "Validated, backed up, and saved {}.",
                        self.layout.config_path().display()
                    ),
                    is_error: false,
                })
            }
            ConfigScope::Global => {
                let current = self.global_cfg.read().await.clone();
                let mut val = serde_json::to_value(&current)
                    .map_err(|e| ZhermexError::Config(e.to_string()))?;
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
                updated.save(&self.home.config_path(), Some(&self.home.backups_dir()))?;
                *self.global_cfg.write().await = updated;
                Ok(ToolOutput {
                    content: format!(
                        "Validated, backed up, saved, and reloaded {}.",
                        self.home.config_path().display()
                    ),
                    is_error: false,
                })
            }
        }
    }
}
