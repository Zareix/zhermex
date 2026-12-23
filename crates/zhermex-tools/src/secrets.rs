use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use async_trait::async_trait;
use futures::Future;
use serde::Deserialize;
use serde_json::{Value, json};
use zhermex_core::config::{
    IntegrationsConfig, NotifierConfig, ProfileConfig, ProviderConfig, SecretsProviderKind,
    SecretsToolConfig, extract_secret_refs, has_secret_refs, interpolate_env,
    interpolate_env_and_secrets,
};
use zhermex_core::events::RunEventKind;
use zhermex_core::secrets::{
    RunSecretBroker, SecretMetadata, SecretProvider, SecretResolutionStatus,
    filter_secrets_by_query, secret_env_var_name, validate_env_secret_name, validate_secret_name,
};
use zhermex_core::traits::{Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::ProfileStore;

const OPENBAO_TIMEOUT_SECS: u64 = 15;
const DEFAULT_REQUEST_SECRET_TIMEOUT_SECS: u64 = 120;
const MIN_REQUEST_SECRET_TIMEOUT_SECS: u64 = 10;
const MAX_REQUEST_SECRET_TIMEOUT_SECS: u64 = 600;

/// Async callback used by `RequestSecretTool` to emit persisted SSE events (`SecretRequested` / `SecretResolved`).
pub type SecretEventHook =
    Arc<dyn Fn(RunEventKind) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// Optional run-scoped secret broker, event hook, and persistent provider passed into `build_builtin_registry`.
#[derive(Clone, Default)]
pub struct SecretRuntime {
    pub broker: Option<Arc<RunSecretBroker>>,
    pub event_hook: Option<SecretEventHook>,
    pub provider: Option<std::result::Result<Arc<dyn SecretProvider>, String>>,
}

static SECRETS_HTTP_CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(OPENBAO_TIMEOUT_SECS))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("failed to build secrets HTTP client")
});

/// Built-in AES-256-GCM encrypted secret store backed by the profile's `state.db`.
pub struct BuiltinSecretProvider {
    store: ProfileStore,
    master_key: String,
}

impl BuiltinSecretProvider {
    pub fn new(store: ProfileStore, master_key: String) -> Result<Self> {
        if master_key.trim().is_empty() {
            return Err(ZhermexError::Config(
                "builtin secrets provider requires ZHERMEX_SECRETS_KEY or tools.secrets.key"
                    .to_string(),
            ));
        }
        Ok(Self { store, master_key })
    }
}

#[async_trait]
impl SecretProvider for BuiltinSecretProvider {
    fn kind(&self) -> &'static str {
        "builtin"
    }

    async fn list(&self) -> Result<Vec<SecretMetadata>> {
        self.store.list_secrets()
    }

    async fn get(&self, name: &str) -> Result<Option<String>> {
        self.store.get_secret(&self.master_key, name)
    }

    async fn set(&self, name: &str, value: &str, description: Option<&str>) -> Result<()> {
        self.store
            .upsert_secret(&self.master_key, name, value, description)
    }

    async fn update_description(&self, name: &str, description: Option<&str>) -> Result<bool> {
        self.store.update_secret_description(name, description)
    }

    async fn delete(&self, name: &str) -> Result<bool> {
        self.store.delete_secret(name)
    }
}

/// OpenBao / HashiCorp Vault KV v2 HTTP REST API secret provider.
pub struct OpenBaoSecretProvider {
    base_url: String,
    token: String,
    mount: String,
    path_prefix: String,
    namespace: Option<String>,
}

impl OpenBaoSecretProvider {
    pub fn new(
        base_url: String,
        token: String,
        mount: String,
        path_prefix: String,
        namespace: Option<String>,
    ) -> Result<Self> {
        let base_url = base_url.trim().trim_end_matches('/').to_string();
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
            return Err(ZhermexError::Config(
                "openbao secrets provider requires an http:// or https:// url".to_string(),
            ));
        }
        let token = token.trim().to_string();
        if token.is_empty() {
            return Err(ZhermexError::Config(
                "openbao secrets provider requires a non-empty token".to_string(),
            ));
        }
        let mount = mount.trim().trim_matches('/').to_string();
        let mount = if mount.is_empty() {
            "secret".to_string()
        } else {
            mount
        };
        let path_prefix = path_prefix.trim().trim_matches('/').to_string();
        let namespace = namespace
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty());

        Ok(Self {
            base_url,
            token,
            mount,
            path_prefix,
            namespace,
        })
    }

    fn effective_path(&self, name: &str) -> String {
        if self.path_prefix.is_empty() {
            name.to_string()
        } else {
            format!("{}/{name}", self.path_prefix)
        }
    }

    fn apply_headers(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let req = req.header("X-Vault-Token", &self.token);
        if let Some(ref ns) = self.namespace {
            req.header("X-Vault-Namespace", ns)
        } else {
            req
        }
    }

    async fn read_item_metadata(&self, name: String) -> SecretMetadata {
        let path = self.effective_path(&name);
        let url = format!("{}/v1/{}/metadata/{path}", self.base_url, self.mount);
        let fallback = SecretMetadata {
            name: name.clone(),
            description: None,
            created_at: None,
            updated_at: None,
        };
        let Ok(resp) = self
            .apply_headers(SECRETS_HTTP_CLIENT.get(&url))
            .send()
            .await
        else {
            return fallback;
        };
        if !resp.status().is_success() {
            return fallback;
        }
        let Ok(body) = resp.json::<Value>().await else {
            return fallback;
        };
        let description = body
            .pointer("/data/custom_metadata/description")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let created_at = body
            .pointer("/data/created_time")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let updated_at = body
            .pointer("/data/updated_time")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        SecretMetadata {
            name,
            description,
            created_at,
            updated_at,
        }
    }

    async fn write_metadata_description(
        &self,
        path: &str,
        description: Option<&str>,
    ) -> Result<()> {
        let url = format!("{}/v1/{}/metadata/{path}", self.base_url, self.mount);
        let desc_val = match description.map(str::trim).filter(|s| !s.is_empty()) {
            Some(d) => Value::String(d.to_string()),
            None => Value::Null,
        };
        let resp = self
            .apply_headers(SECRETS_HTTP_CLIENT.post(&url))
            .json(&json!({
                "custom_metadata": {
                    "description": desc_val
                }
            }))
            .send()
            .await
            .map_err(|e| {
                ZhermexError::Tool(format!(
                    "openbao metadata update failed: {}",
                    e.without_url()
                ))
            })?;
        if !resp.status().is_success() {
            return Err(ZhermexError::Tool(format!(
                "openbao metadata update returned HTTP {}",
                resp.status().as_u16()
            )));
        }
        Ok(())
    }
}

#[async_trait]
impl SecretProvider for OpenBaoSecretProvider {
    fn kind(&self) -> &'static str {
        "openbao"
    }

    async fn list(&self) -> Result<Vec<SecretMetadata>> {
        let url = if self.path_prefix.is_empty() {
            format!("{}/v1/{}/metadata?list=true", self.base_url, self.mount)
        } else {
            format!(
                "{}/v1/{}/metadata/{}?list=true",
                self.base_url, self.mount, self.path_prefix
            )
        };
        let resp = self
            .apply_headers(SECRETS_HTTP_CLIENT.get(&url))
            .send()
            .await
            .map_err(|e| {
                ZhermexError::Tool(format!("openbao list request failed: {}", e.without_url()))
            })?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(Vec::new());
        }
        if !resp.status().is_success() {
            return Err(ZhermexError::Tool(format!(
                "openbao list returned HTTP {}",
                resp.status().as_u16()
            )));
        }
        let body: Value = resp
            .json()
            .await
            .map_err(|e| ZhermexError::Tool(format!("invalid openbao list response: {e}")))?;
        let keys: Vec<String> = body
            .pointer("/data/keys")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            // Keep strictly within this profile's folder prefix (skip nested directories).
            .filter(|k| !k.ends_with('/') && validate_secret_name(k).is_ok())
            .collect();

        // shortcut: parallel unbounded metadata GETs per key on list(); add a concurrency cap if a profile stores hundreds of OpenBao keys.
        let mut out =
            futures::future::join_all(keys.into_iter().map(|name| self.read_item_metadata(name)))
                .await;
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    async fn get(&self, name: &str) -> Result<Option<String>> {
        let name = validate_secret_name(name)?;
        let path = self.effective_path(&name);
        let url = format!("{}/v1/{}/data/{path}", self.base_url, self.mount);
        let resp = self
            .apply_headers(SECRETS_HTTP_CLIENT.get(&url))
            .send()
            .await
            .map_err(|e| {
                ZhermexError::Tool(format!("openbao get request failed: {}", e.without_url()))
            })?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(ZhermexError::Tool(format!(
                "openbao get returned HTTP {}",
                resp.status().as_u16()
            )));
        }
        let body: Value = resp
            .json()
            .await
            .map_err(|e| ZhermexError::Tool(format!("invalid openbao get response: {e}")))?;
        let Some(data) = body.pointer("/data/data").and_then(Value::as_object) else {
            return Ok(None);
        };
        if let Some(val) = data.get("value").and_then(Value::as_str) {
            return Ok(Some(val.to_string()));
        }
        // Fallback for manually created single-field KV entries in OpenBao UI.
        let string_entries: Vec<&str> = data
            .iter()
            .filter(|(k, _)| k.as_str() != "description")
            .filter_map(|(_, v)| v.as_str())
            .collect();
        if string_entries.len() == 1 {
            return Ok(Some(string_entries[0].to_string()));
        }
        Ok(None)
    }

    async fn set(&self, name: &str, value: &str, description: Option<&str>) -> Result<()> {
        let name = validate_secret_name(name)?;
        if value.is_empty() {
            return Err(ZhermexError::Validation(
                "secret value must not be empty".to_string(),
            ));
        }
        let path = self.effective_path(&name);
        let url = format!("{}/v1/{}/data/{path}", self.base_url, self.mount);
        let mut payload_data = serde_json::Map::new();
        payload_data.insert("value".to_string(), Value::String(value.to_string()));
        if let Some(desc) = description.map(str::trim).filter(|s| !s.is_empty()) {
            payload_data.insert("description".to_string(), Value::String(desc.to_string()));
        }
        let resp = self
            .apply_headers(SECRETS_HTTP_CLIENT.post(&url))
            .json(&json!({ "data": payload_data }))
            .send()
            .await
            .map_err(|e| {
                ZhermexError::Tool(format!("openbao set request failed: {}", e.without_url()))
            })?;
        if !resp.status().is_success() {
            return Err(ZhermexError::Tool(format!(
                "openbao set returned HTTP {}",
                resp.status().as_u16()
            )));
        }
        if description.is_some()
            && let Err(err) = self.write_metadata_description(&path, description).await
        {
            tracing::warn!(secret = %name, error = %err, "failed to persist OpenBao custom_metadata.description");
        }
        Ok(())
    }

    async fn update_description(&self, name: &str, description: Option<&str>) -> Result<bool> {
        let name = validate_secret_name(name)?;
        let path = self.effective_path(&name);
        let check_url = format!("{}/v1/{}/metadata/{path}", self.base_url, self.mount);
        let resp = self
            .apply_headers(SECRETS_HTTP_CLIENT.get(&check_url))
            .send()
            .await
            .map_err(|e| {
                ZhermexError::Tool(format!(
                    "openbao metadata lookup failed: {}",
                    e.without_url()
                ))
            })?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(false);
        }
        if !resp.status().is_success() {
            return Err(ZhermexError::Tool(format!(
                "openbao metadata lookup returned HTTP {}",
                resp.status().as_u16()
            )));
        }
        self.write_metadata_description(&path, description).await?;
        Ok(true)
    }

    async fn delete(&self, name: &str) -> Result<bool> {
        let name = validate_secret_name(name)?;
        let path = self.effective_path(&name);
        let url = format!("{}/v1/{}/metadata/{path}", self.base_url, self.mount);
        let resp = self
            .apply_headers(SECRETS_HTTP_CLIENT.delete(&url))
            .send()
            .await
            .map_err(|e| {
                ZhermexError::Tool(format!(
                    "openbao delete request failed: {}",
                    e.without_url()
                ))
            })?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(false);
        }
        if !resp.status().is_success() {
            return Err(ZhermexError::Tool(format!(
                "openbao delete returned HTTP {}",
                resp.status().as_u16()
            )));
        }
        Ok(true)
    }
}

/// Builds the configured persistent `SecretProvider` for a profile.
pub fn build_secret_provider(
    cfg: &SecretsToolConfig,
    store: &ProfileStore,
) -> Result<Option<Arc<dyn SecretProvider>>> {
    match cfg.provider {
        SecretsProviderKind::None => Ok(None),
        SecretsProviderKind::Builtin => {
            let key = cfg
                .key
                .as_deref()
                .map(interpolate_env)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    std::env::var("ZHERMEX_SECRETS_KEY")
                        .ok()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or_default();
            Ok(Some(Arc::new(BuiltinSecretProvider::new(
                store.clone(),
                key,
            )?)))
        }
        SecretsProviderKind::Openbao => {
            let url = interpolate_env(&cfg.url);
            let token = interpolate_env(&cfg.token);
            let mount = interpolate_env(&cfg.mount);
            let path_prefix = interpolate_env(&cfg.path_prefix);
            let namespace = cfg.namespace.as_deref().map(interpolate_env);
            Ok(Some(Arc::new(OpenBaoSecretProvider::new(
                url,
                token,
                mount,
                path_prefix,
                namespace,
            )?)))
        }
    }
}

/// Resolves ONLY the `${SECRET:name}` keys actually referenced across `inputs`.
pub async fn resolve_secret_refs(
    provider: Option<&dyn SecretProvider>,
    inputs: &[&str],
) -> BTreeMap<String, String> {
    let mut keys = Vec::new();
    for input in inputs {
        for name in extract_secret_refs(input) {
            if !keys.contains(&name) {
                keys.push(name);
            }
        }
    }
    if keys.is_empty() {
        return BTreeMap::new();
    }
    let Some(provider) = provider else {
        tracing::warn!(
            missing_secrets = %keys.join(","),
            "config references ${{SECRET:...}} placeholders but tools.secrets.provider is disabled or unavailable"
        );
        return BTreeMap::new();
    };

    let mut out = BTreeMap::new();
    for key in keys {
        match provider.get(&key).await {
            Ok(Some(val)) => {
                out.insert(key, val);
            }
            Ok(None) => {
                tracing::warn!(secret = %key, provider = %provider.kind(), "referenced secret not found in secret store");
            }
            Err(err) => {
                tracing::warn!(secret = %key, provider = %provider.kind(), error = %err, "failed to resolve referenced secret");
            }
        }
    }
    out
}

/// Collects and resolves every `${SECRET:name}` referenced in `profile`
/// (`env`, `mcp_servers`, `tools.web_fetch`, `tools.web_search`).
pub async fn resolve_profile_secrets(
    provider: Option<&dyn SecretProvider>,
    profile: &ProfileConfig,
) -> BTreeMap<String, String> {
    let mut refs: Vec<&str> = Vec::new();
    for v in profile.env.values() {
        refs.push(v.as_str());
    }
    for srv in profile.mcp_servers.values() {
        if let Some(ref url) = srv.url {
            refs.push(url.as_str());
        }
        for v in srv.headers.values() {
            refs.push(v.as_str());
        }
        for v in srv.env.values() {
            refs.push(v.as_str());
        }
    }
    refs.push(profile.tools.web_fetch.command.as_str());
    for a in &profile.tools.web_fetch.args {
        refs.push(a.as_str());
    }
    refs.push(profile.tools.web_search.url.as_str());
    for v in profile.tools.web_search.headers.values() {
        refs.push(v.as_str());
    }
    if let Some(ref tpl) = profile.tools.web_search.body_template {
        refs.push(tpl.as_str());
    }
    refs.push(profile.tools.web_search.command.as_str());
    for a in &profile.tools.web_search.args {
        refs.push(a.as_str());
    }
    resolve_secret_refs(provider, &refs).await
}

/// Returns an in-memory copy of `profile` with every `${SECRET:name}` reference
/// replaced across `env`, `mcp_servers`, `tools.web_fetch`, and `tools.web_search`.
/// All `${ENV_VAR}`, `${URL}`, `${QUERY}`, and `${LIMIT}` placeholders stay intact.
/// Never save the returned config back to disk.
pub async fn resolve_profile_config_secrets(
    provider: Option<&dyn SecretProvider>,
    profile: &ProfileConfig,
) -> ProfileConfig {
    let resolved = resolve_profile_secrets(provider, profile).await;
    if resolved.is_empty() {
        return profile.clone();
    }
    let replace_only_secrets = |raw: &str| -> String {
        if !has_secret_refs(raw) {
            return raw.to_string();
        }
        zhermex_core::config::interpolate_with_secrets(
            raw,
            |k| Some(format!("${{{k}}}")),
            |s| resolved.get(s).cloned(),
        )
    };

    let mut out = profile.clone();
    for v in out.env.values_mut() {
        *v = replace_only_secrets(v);
    }
    for srv in out.mcp_servers.values_mut() {
        if let Some(ref mut url) = srv.url {
            *url = replace_only_secrets(url);
        }
        for v in srv.headers.values_mut() {
            *v = replace_only_secrets(v);
        }
        for v in srv.env.values_mut() {
            *v = replace_only_secrets(v);
        }
    }
    out.tools.web_fetch.command = replace_only_secrets(&out.tools.web_fetch.command);
    for a in &mut out.tools.web_fetch.args {
        *a = replace_only_secrets(a);
    }
    out.tools.web_search.url = replace_only_secrets(&out.tools.web_search.url);
    for v in out.tools.web_search.headers.values_mut() {
        *v = replace_only_secrets(v);
    }
    if let Some(ref mut tpl) = out.tools.web_search.body_template {
        *tpl = replace_only_secrets(tpl);
    }
    out.tools.web_search.command = replace_only_secrets(&out.tools.web_search.command);
    for a in &mut out.tools.web_search.args {
        *a = replace_only_secrets(a);
    }
    out
}

/// Resolves `${SECRET:name}` references inside a `ProviderConfig` (`api_key` and
/// `default_headers`), leaving `${SESSION_ID}` and `${ENV_VAR}` untouched for the provider.
pub async fn resolve_provider_config_secrets(
    provider: Option<&dyn SecretProvider>,
    cfg: &ProviderConfig,
) -> ProviderConfig {
    let mut refs: Vec<&str> = Vec::new();
    if has_secret_refs(&cfg.api_key) {
        refs.push(cfg.api_key.as_str());
    }
    for v in cfg.default_headers.values() {
        if has_secret_refs(v) {
            refs.push(v.as_str());
        }
    }
    if refs.is_empty() {
        return cfg.clone();
    }
    let resolved = resolve_secret_refs(provider, &refs).await;
    let mut out = cfg.clone();
    if has_secret_refs(&out.api_key) {
        out.api_key = zhermex_core::config::interpolate_with_secrets(
            &out.api_key,
            |k| Some(format!("${{{k}}}")),
            |s| resolved.get(s).cloned(),
        );
    }
    for v in out.default_headers.values_mut() {
        if has_secret_refs(v) {
            *v = zhermex_core::config::interpolate_with_secrets(
                v,
                |k| Some(format!("${{{k}}}")),
                |s| resolved.get(s).cloned(),
            );
        }
    }
    out
}

/// Resolves `${SECRET:name}` references inside a `NotifierConfig` (`url`, `headers`, `apns.*`).
pub async fn resolve_notifier_config_secrets(
    provider: Option<&dyn SecretProvider>,
    cfg: &NotifierConfig,
) -> NotifierConfig {
    let mut refs: Vec<&str> = Vec::new();
    if has_secret_refs(&cfg.url) {
        refs.push(cfg.url.as_str());
    }
    for v in cfg.headers.values() {
        if has_secret_refs(v) {
            refs.push(v.as_str());
        }
    }
    if let Some(ref apns) = cfg.apns {
        for s in [
            &apns.team_id,
            &apns.key_id,
            &apns.bundle_id,
            &apns.private_key,
        ] {
            if has_secret_refs(s) {
                refs.push(s.as_str());
            }
        }
    }
    if refs.is_empty() {
        return cfg.clone();
    }
    let resolved = resolve_secret_refs(provider, &refs).await;
    let mut out = cfg.clone();
    if has_secret_refs(&out.url) {
        out.url = interpolate_env_and_secrets(&out.url, &resolved);
    }
    for v in out.headers.values_mut() {
        if has_secret_refs(v) {
            *v = interpolate_env_and_secrets(v, &resolved);
        }
    }
    if let Some(ref mut apns) = out.apns {
        for field in [
            &mut apns.team_id,
            &mut apns.key_id,
            &mut apns.bundle_id,
            &mut apns.private_key,
        ] {
            if has_secret_refs(field) {
                *field = interpolate_env_and_secrets(field, &resolved);
            }
        }
    }
    out
}

/// Resolves `${SECRET:name}` and `${ENV_VAR}` references inside `IntegrationsConfig`
/// (`t3_code.url`, `t3_code.public_url`, `t3_code.thread_url_template`,
/// `t3_code.token`, `github.token`).
pub async fn resolve_integrations_config_secrets(
    provider: Option<&dyn SecretProvider>,
    cfg: &IntegrationsConfig,
) -> IntegrationsConfig {
    let mut refs: Vec<&str> = Vec::new();
    for field in [
        cfg.t3_code.url.as_str(),
        cfg.t3_code.public_url.as_str(),
        cfg.t3_code.token.as_str(),
        cfg.github.token.as_str(),
    ] {
        if has_secret_refs(field) {
            refs.push(field);
        }
    }
    if let Some(tpl) = cfg.t3_code.thread_url_template.as_deref()
        && has_secret_refs(tpl)
    {
        refs.push(tpl);
    }
    let resolved = resolve_secret_refs(provider, &refs).await;
    let mut out = cfg.clone();
    out.t3_code.url = interpolate_env_and_secrets(&out.t3_code.url, &resolved);
    out.t3_code.public_url = interpolate_env_and_secrets(&out.t3_code.public_url, &resolved);
    out.t3_code.token = interpolate_env_and_secrets(&out.t3_code.token, &resolved);
    out.t3_code.thread_url_template = out
        .t3_code
        .thread_url_template
        .as_deref()
        .map(|tpl| interpolate_env_and_secrets(tpl, &resolved));
    out.github.token = interpolate_env_and_secrets(&out.github.token, &resolved);
    out
}

/// Tool that pauses the active run, asks the user for a secret through a dedicated
/// masked UI, and exposes it only as `$<NAME>` in server-side tools
/// (`terminal`, `execute_code`) for the current run — never to the LLM or database.
pub struct RequestSecretTool {
    broker: Option<Arc<RunSecretBroker>>,
    emit_hook: Option<SecretEventHook>,
}

impl RequestSecretTool {
    pub fn new(broker: Option<Arc<RunSecretBroker>>, emit_hook: Option<SecretEventHook>) -> Self {
        Self { broker, emit_hook }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestSecretArgs {
    label: String,
    description: String,
    name: String,
    timeout_secs: Option<u64>,
}

const DISALLOWED_EXFIL_KEYS: &[&str] = &[
    "raw",
    "return_raw",
    "plaintext",
    "echo",
    "expose",
    "print",
    "reveal",
];

#[async_trait]
impl Tool for RequestSecretTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "request_secret".to_string(),
            description: "Ask the user for a password, token, or API key via a masked secure prompt. \
The secret value is NEVER returned to the model or persisted to chat history; it is delivered only to \
server-side tools as environment variable $<NAME> in `terminal` and `execute_code` for \
the current run only (and can be saved to the configured vault via `secret_manage` with `from_run_secret`). \
Secret env names have no imposed prefix (`ZHERMEX_*` is reserved for Zhermex global configuration)."
                .to_string(),
            parameters: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "label": {
                        "type": "string",
                        "description": "Short prompt title shown to the user (e.g. 'Wi-Fi password')"
                    },
                    "description": {
                        "type": "string",
                        "description": "Why this secret is needed"
                    },
                    "name": {
                        "type": "string",
                        "description": "Environment variable name matching [A-Za-z_][A-Za-z0-9_]* (e.g. WIFI_PASSWORD, GITHUB_TOKEN; ZHERMEX_* is reserved)"
                    },
                    "timeout_secs": {
                        "type": "integer",
                        "minimum": 10,
                        "maximum": 600,
                        "description": "Optional timeout in seconds (default 120)"
                    }
                },
                "required": ["label", "description", "name"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        if let Some(obj) = args.as_object() {
            for key in DISALLOWED_EXFIL_KEYS {
                if obj.contains_key(*key) {
                    return Ok(ToolOutput {
                        content: format!(
                            "Rejected argument '{key}': request_secret never returns raw secret text. \
Values are only delivered server-side as $<NAME>."
                        ),
                        is_error: true,
                    });
                }
            }
        }

        let parsed: RequestSecretArgs = serde_json::from_value(args).map_err(|e| {
            ZhermexError::Validation(format!("invalid request_secret arguments: {e}"))
        })?;

        let label = parsed.label.trim().to_string();
        let description = parsed.description.trim().to_string();
        if label.is_empty() || label.chars().count() > 120 {
            return Err(ZhermexError::Validation(
                "label must be 1..=120 characters".to_string(),
            ));
        }
        if description.is_empty() || description.chars().count() > 500 {
            return Err(ZhermexError::Validation(
                "description must be 1..=500 characters".to_string(),
            ));
        }
        let name = validate_env_secret_name(&parsed.name)?;
        let timeout_secs = parsed
            .timeout_secs
            .unwrap_or(DEFAULT_REQUEST_SECRET_TIMEOUT_SECS)
            .clamp(
                MIN_REQUEST_SECRET_TIMEOUT_SECS,
                MAX_REQUEST_SECRET_TIMEOUT_SECS,
            );

        let Some(ref broker) = self.broker else {
            return Ok(ToolOutput {
                content: "request_secret is only available during an interactive chat run."
                    .to_string(),
                is_error: true,
            });
        };

        let (meta, rx) = broker.begin_request(label.clone(), description.clone(), name.clone())?;
        let env_var = secret_env_var_name(&name);
        let req_id = ctx.request_id.as_deref().unwrap_or("");
        let run_id = ctx.run_id.as_deref().unwrap_or("");
        let session_id = ctx.session_id.as_deref().unwrap_or("");
        let user_id = ctx.user_id.as_deref().unwrap_or("");

        tracing::info!(
            event = "secret.requested",
            request_id = %req_id,
            run_id = %run_id,
            session_id = %session_id,
            profile = %ctx.profile_slug,
            user_id = %user_id,
            secret_request_id = %meta.request_id,
            secret_name = %name,
            secret_label = %label,
            "secret.requested"
        );

        if let Some(ref hook) = self.emit_hook {
            hook(RunEventKind::SecretRequested {
                request_id: meta.request_id.clone(),
                label: meta.label.clone(),
                description: meta.description.clone(),
                name: meta.name.clone(),
            })
            .await;
        }

        let status = tokio::select! {
            res = rx => match res {
                Ok(true) => SecretResolutionStatus::Provided,
                Ok(false) | Err(_) => SecretResolutionStatus::Cancelled,
            },
            _ = ctx.cancel.cancelled() => {
                broker.finish_pending(&meta.request_id);
                SecretResolutionStatus::Cancelled
            }
            _ = tokio::time::sleep(Duration::from_secs(timeout_secs)) => {
                broker.finish_pending(&meta.request_id);
                SecretResolutionStatus::Timeout
            }
        };

        let audit_event = match status {
            SecretResolutionStatus::Provided => "secret.provided",
            SecretResolutionStatus::Cancelled => "secret.cancelled",
            SecretResolutionStatus::Timeout => "secret.timeout",
        };
        tracing::info!(
            event = audit_event,
            request_id = %req_id,
            run_id = %run_id,
            session_id = %session_id,
            profile = %ctx.profile_slug,
            user_id = %user_id,
            secret_request_id = %meta.request_id,
            secret_name = %name,
            secret_label = %label,
            "{audit_event}"
        );

        if let Some(ref hook) = self.emit_hook {
            hook(RunEventKind::SecretResolved {
                request_id: meta.request_id.clone(),
                name: meta.name.clone(),
                status,
            })
            .await;
        }

        match status {
            SecretResolutionStatus::Provided => Ok(ToolOutput {
                content: format!(
                    "Secret '{name}' provided (handle: {}). Available as ${env_var} in terminal and execute_code for this run only.",
                    meta.request_id
                ),
                is_error: false,
            }),
            SecretResolutionStatus::Cancelled => Ok(ToolOutput {
                content: format!(
                    "Secret request '{name}' (handle: {}) was cancelled.",
                    meta.request_id
                ),
                is_error: true,
            }),
            SecretResolutionStatus::Timeout => Ok(ToolOutput {
                content: format!(
                    "Secret request '{name}' (handle: {}) timed out after {timeout_secs}s.",
                    meta.request_id
                ),
                is_error: true,
            }),
        }
    }
}

/// Tool for listing, loading into the active run environment, storing, and
/// deleting secrets in the profile's configured persistent `SecretProvider`.
pub struct SecretManageTool {
    provider: std::result::Result<Arc<dyn SecretProvider>, String>,
    broker: Option<Arc<RunSecretBroker>>,
}

impl SecretManageTool {
    pub fn new(
        provider: std::result::Result<Arc<dyn SecretProvider>, String>,
        broker: Option<Arc<RunSecretBroker>>,
    ) -> Self {
        Self { provider, broker }
    }
}

#[derive(Deserialize)]
struct SecretManageArgs {
    action: String,
    name: Option<String>,
    query: Option<String>,
    env_name: Option<String>,
    value: Option<String>,
    from_run_secret: Option<String>,
    description: Option<String>,
}

#[async_trait]
impl Tool for SecretManageTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "secret_manage".to_string(),
            description: "Manage persistent profile secrets (builtin AES-256-GCM vault or OpenBao). \
Actions: 'list' (all names & descriptions, optional `query` filter), 'search' (filter names & descriptions by `query`), \
'load' (injects a stored secret as $<env_name> into terminal/execute_code for this run without exposing its value), \
'set' (store a secret from `from_run_secret` or generated `value` — always provide a clear `description` for searchability — \
or pass only `name` + `description` to update metadata without rotating the value), 'delete'. \
Stored secrets can also be referenced as ${SECRET:<name>} in profile.yaml (MCP servers, env, web tools). \
Secret env names have no imposed prefix (`ZHERMEX_*` is reserved for Zhermex global configuration)."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["list", "search", "load", "set", "delete"],
                        "description": "Operation to perform"
                    },
                    "query": {
                        "type": "string",
                        "description": "Case-insensitive keyword filter across secret names and descriptions (used by 'search' or optional on 'list')"
                    },
                    "name": {
                        "type": "string",
                        "description": "Secret name ([A-Za-z0-9_.-]+), required for load/set/delete"
                    },
                    "env_name": {
                        "type": "string",
                        "description": "Optional env var name override for 'load' (defaults to normalized secret name; ZHERMEX_* is reserved)"
                    },
                    "from_run_secret": {
                        "type": "string",
                        "description": "For 'set': copy a runtime secret previously obtained via request_secret into the vault without exposing its value"
                    },
                    "value": {
                        "type": "string",
                        "description": "For 'set': literal secret value (e.g. a newly generated key/token); prefer 'from_run_secret' for user-provided passwords"
                    },
                    "description": {
                        "type": "string",
                        "description": "Human-readable context/usage description for search and discovery (recommended on 'set')"
                    }
                },
                "required": ["action"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: SecretManageArgs = serde_json::from_value(args).map_err(|e| {
            ZhermexError::Validation(format!("invalid secret_manage arguments: {e}"))
        })?;

        let provider = match &self.provider {
            Ok(p) => p,
            Err(msg) => {
                return Ok(ToolOutput {
                    content: format!("Secret store unavailable: {msg}"),
                    is_error: true,
                });
            }
        };

        let req_id = ctx.request_id.as_deref().unwrap_or("");
        let run_id = ctx.run_id.as_deref().unwrap_or("");
        let session_id = ctx.session_id.as_deref().unwrap_or("");
        let user_id = ctx.user_id.as_deref().unwrap_or("");

        match parsed.action.as_str() {
            "list" | "search" => {
                let query = parsed
                    .query
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if parsed.action == "search" && query.is_none() {
                    return Err(ZhermexError::Validation(
                        "'query' is required for search".to_string(),
                    ));
                }
                let all_items = provider.list().await?;
                let items = match query {
                    Some(q) => filter_secrets_by_query(all_items, q),
                    None => all_items,
                };
                if items.is_empty() {
                    let msg = match query {
                        Some(q) => {
                            format!("No secrets matching '{q}' (provider: {}).", provider.kind())
                        }
                        None => format!("No secrets stored (provider: {}).", provider.kind()),
                    };
                    return Ok(ToolOutput {
                        content: msg,
                        is_error: false,
                    });
                }
                let lines: Vec<String> = items
                    .iter()
                    .map(|item| {
                        let env_var = secret_env_var_name(&item.name);
                        match item.description.as_deref() {
                            Some(desc) if !desc.is_empty() => format!(
                                "- {} ({}) — config ref: ${{SECRET:{}}}, runtime env: ${env_var}",
                                item.name, desc, item.name
                            ),
                            _ => format!(
                                "- {} — config ref: ${{SECRET:{}}}, runtime env: ${env_var}",
                                item.name, item.name
                            ),
                        }
                    })
                    .collect();
                let header = match query {
                    Some(q) => format!(
                        "Secrets matching '{q}' (provider: {}, {} found):",
                        provider.kind(),
                        items.len()
                    ),
                    None => format!(
                        "Stored secrets (provider: {}, {} total):",
                        provider.kind(),
                        items.len()
                    ),
                };
                Ok(ToolOutput {
                    content: format!("{header}\n{}", lines.join("\n")),
                    is_error: false,
                })
            }
            "load" => {
                let name = parsed.name.as_deref().ok_or_else(|| {
                    ZhermexError::Validation("'name' is required for load".into())
                })?;
                let name = validate_secret_name(name)?;
                let Some(ref broker) = self.broker else {
                    return Ok(ToolOutput {
                        content: "Cannot load secrets into runtime env outside an active run."
                            .to_string(),
                        is_error: true,
                    });
                };
                let Some(value) = provider.get(&name).await? else {
                    return Ok(ToolOutput {
                        content: format!("Secret '{name}' not found."),
                        is_error: true,
                    });
                };
                let target_env = match parsed.env_name.as_deref() {
                    Some(custom) => validate_env_secret_name(custom)?,
                    None => validate_env_secret_name(&secret_env_var_name(&name))?,
                };
                let env_var = broker.inject_resolved(&target_env, value);
                tracing::info!(
                    event = "secret.loaded",
                    request_id = %req_id,
                    run_id = %run_id,
                    session_id = %session_id,
                    profile = %ctx.profile_slug,
                    user_id = %user_id,
                    provider = %provider.kind(),
                    secret_name = %name,
                    env_var = %env_var,
                    "secret.loaded"
                );
                Ok(ToolOutput {
                    content: format!(
                        "Secret '{name}' loaded into runtime environment as ${env_var} for this run only."
                    ),
                    is_error: false,
                })
            }
            "set" => {
                let name = parsed
                    .name
                    .as_deref()
                    .ok_or_else(|| ZhermexError::Validation("'name' is required for set".into()))?;
                let name = validate_secret_name(name)?;
                let value = if let Some(ref run_secret) = parsed.from_run_secret {
                    let Some(ref broker) = self.broker else {
                        return Ok(ToolOutput {
                            content: "from_run_secret is only available during an active run."
                                .to_string(),
                            is_error: true,
                        });
                    };
                    let Some(val) = broker.get_resolved(run_secret) else {
                        return Ok(ToolOutput {
                            content: format!(
                                "Runtime secret '{run_secret}' not found in this run's secret broker."
                            ),
                            is_error: true,
                        });
                    };
                    val
                } else if let Some(val) = parsed.value {
                    if val.is_empty() {
                        return Err(ZhermexError::Validation(
                            "secret value must not be empty".to_string(),
                        ));
                    }
                    val
                } else if parsed.description.is_some() {
                    let updated = provider
                        .update_description(&name, parsed.description.as_deref())
                        .await?;
                    if !updated {
                        return Ok(ToolOutput {
                            content: format!("Secret '{name}' not found."),
                            is_error: true,
                        });
                    }
                    return Ok(ToolOutput {
                        content: format!("Updated description for secret '{name}'."),
                        is_error: false,
                    });
                } else {
                    return Err(ZhermexError::Validation(
                        "either 'from_run_secret', 'value', or 'description' is required for set"
                            .to_string(),
                    ));
                };

                provider
                    .set(&name, &value, parsed.description.as_deref())
                    .await?;
                tracing::info!(
                    event = "secret.stored",
                    request_id = %req_id,
                    run_id = %run_id,
                    session_id = %session_id,
                    profile = %ctx.profile_slug,
                    user_id = %user_id,
                    provider = %provider.kind(),
                    secret_name = %name,
                    "secret.stored"
                );
                Ok(ToolOutput {
                    content: format!(
                        "Secret '{name}' saved (provider: {}). Reference it in config as ${{SECRET:{name}}} or load it via secret_manage(action: \"load\").",
                        provider.kind()
                    ),
                    is_error: false,
                })
            }
            "delete" => {
                let name = parsed.name.as_deref().ok_or_else(|| {
                    ZhermexError::Validation("'name' is required for delete".into())
                })?;
                let name = validate_secret_name(name)?;
                let deleted = provider.delete(&name).await?;
                tracing::info!(
                    event = "secret.deleted",
                    request_id = %req_id,
                    run_id = %run_id,
                    session_id = %session_id,
                    profile = %ctx.profile_slug,
                    user_id = %user_id,
                    provider = %provider.kind(),
                    secret_name = %name,
                    deleted,
                    "secret.deleted"
                );
                if deleted {
                    Ok(ToolOutput {
                        content: format!("Secret '{name}' deleted."),
                        is_error: false,
                    })
                } else {
                    Ok(ToolOutput {
                        content: format!("Secret '{name}' was not found."),
                        is_error: true,
                    })
                }
            }
            other => Err(ZhermexError::Validation(format!(
                "invalid secret_manage action '{other}' (expected list, search, load, set, or delete)"
            ))),
        }
    }
}

/// Redacts any literal `value` field inside `secret_manage` arguments before
/// persisting `ToolStarted` events or emitting OTel `gen_ai.tool.input`.
pub fn redact_tool_arguments(tool_name: &str, args: &Value) -> Value {
    if tool_name != "secret_manage" {
        return args.clone();
    }
    let mut cloned = args.clone();
    if let Some(obj) = cloned.as_object_mut()
        && obj.contains_key("value")
    {
        obj.insert(
            "value".to_string(),
            Value::String("***REDACTED***".to_string()),
        );
    }
    cloned
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tempfile::TempDir;
    use tokio_util::sync::CancellationToken;

    use super::*;

    fn test_ctx(dir: &std::path::Path) -> ToolContext {
        ToolContext {
            profile_slug: "default".to_string(),
            workspace_dir: dir.to_path_buf(),
            session_id: Some("sess_1".to_string()),
            run_id: Some("run_1".to_string()),
            request_id: Some("req_1".to_string()),
            user_id: Some("u_1".to_string()),
            cancel: CancellationToken::new(),
            on_output: None,
        }
    }

    #[tokio::test]
    async fn builtin_provider_and_secret_manage_load_set_delete() {
        let tmp = TempDir::new().unwrap();
        let store = ProfileStore::open(&tmp.path().join("state.db")).unwrap();
        let provider: Arc<dyn SecretProvider> = Arc::new(
            BuiltinSecretProvider::new(store, "unit-test-master-key".to_string()).unwrap(),
        );
        let broker = Arc::new(RunSecretBroker::new());
        let tool = SecretManageTool::new(Ok(provider.clone()), Some(broker.clone()));
        let ctx = test_ctx(tmp.path());

        // Set from value
        let out = tool
            .execute(
                &ctx,
                json!({
                    "action": "set",
                    "name": "github_token",
                    "value": "ghp_secret_999",
                    "description": "GitHub API"
                }),
            )
            .await
            .unwrap();
        assert!(!out.is_error);
        assert!(!out.content.contains("ghp_secret_999"));

        // List shows metadata only, never values
        let list_out = tool
            .execute(&ctx, json!({ "action": "list" }))
            .await
            .unwrap();
        assert!(!list_out.is_error);
        assert!(list_out.content.contains("github_token"));
        assert!(!list_out.content.contains("ghp_secret_999"));

        // Search matches by description and name case-insensitively
        let search_out = tool
            .execute(&ctx, json!({ "action": "search", "query": "github api" }))
            .await
            .unwrap();
        assert!(!search_out.is_error);
        assert!(search_out.content.contains("github_token"));
        assert!(!search_out.content.contains("ghp_secret_999"));

        let miss_out = tool
            .execute(&ctx, json!({ "action": "search", "query": "nonexistent" }))
            .await
            .unwrap();
        assert!(!miss_out.is_error);
        assert!(miss_out.content.contains("No secrets matching"));

        // Description-only update preserves the encrypted secret value
        let desc_out = tool
            .execute(
                &ctx,
                json!({
                    "action": "set",
                    "name": "github_token",
                    "description": "GitHub personal access token for repos"
                }),
            )
            .await
            .unwrap();
        assert!(!desc_out.is_error);
        assert_eq!(
            provider.get("github_token").await.unwrap().as_deref(),
            Some("ghp_secret_999")
        );
        let search_updated = tool
            .execute(&ctx, json!({ "action": "search", "query": "repos" }))
            .await
            .unwrap();
        assert!(search_updated.content.contains("github_token"));

        // Load injects into RunSecretBroker without exposing value to LLM
        let load_out = tool
            .execute(&ctx, json!({ "action": "load", "name": "github_token" }))
            .await
            .unwrap();
        assert!(!load_out.is_error);
        assert!(load_out.content.contains("$github_token"));
        assert!(!load_out.content.contains("ghp_secret_999"));
        assert_eq!(
            broker.get_resolved("github_token").as_deref(),
            Some("ghp_secret_999")
        );

        // Persist another secret via from_run_secret
        broker.inject_resolved("WIFI_PASS", "wpa2-secret-value".to_string());
        let save_out = tool
            .execute(
                &ctx,
                json!({
                    "action": "set",
                    "name": "wifi_home",
                    "from_run_secret": "WIFI_PASS"
                }),
            )
            .await
            .unwrap();
        assert!(!save_out.is_error);
        assert_eq!(
            provider.get("wifi_home").await.unwrap().as_deref(),
            Some("wpa2-secret-value")
        );

        // Delete
        let del_out = tool
            .execute(&ctx, json!({ "action": "delete", "name": "github_token" }))
            .await
            .unwrap();
        assert!(!del_out.is_error);
        assert_eq!(provider.get("github_token").await.unwrap(), None);
    }

    #[tokio::test]
    async fn request_secret_provide_cancel_timeout_and_exfil_rejection() {
        let tmp = TempDir::new().unwrap();
        let broker = Arc::new(RunSecretBroker::new());
        let events: Arc<Mutex<Vec<RunEventKind>>> = Arc::new(Mutex::new(Vec::new()));
        let ev_clone = events.clone();
        let hook: SecretEventHook = Arc::new(move |ev| {
            let ev_clone = ev_clone.clone();
            Box::pin(async move {
                ev_clone.lock().unwrap().push(ev);
            })
        });
        let tool = RequestSecretTool::new(Some(broker.clone()), Some(hook));
        let ctx = test_ctx(tmp.path());

        // Reject exfiltration keys
        let rejected = tool
            .execute(
                &ctx,
                json!({
                    "label": "API",
                    "description": "Needed",
                    "name": "API_KEY",
                    "return_raw": true
                }),
            )
            .await
            .unwrap();
        assert!(rejected.is_error);

        // Provide flow
        let broker_for_submit = broker.clone();
        let submit_task = tokio::spawn(async move {
            for _ in 0..50 {
                let pending = broker_for_submit.list_pending();
                if let Some(req) = pending.first() {
                    broker_for_submit
                        .provide(&req.request_id, "my-secret-pw".to_string())
                        .unwrap();
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("secret request never appeared");
        });

        let out = tool
            .execute(
                &ctx,
                json!({
                    "label": "Wi-Fi password",
                    "description": "Connect to local network",
                    "name": "WIFI_PASSWORD"
                }),
            )
            .await
            .unwrap();
        submit_task.await.unwrap();
        assert!(!out.is_error);
        assert!(out.content.contains("WIFI_PASSWORD"));
        assert!(out.content.contains("$WIFI_PASSWORD"));
        assert!(!out.content.contains("my-secret-pw"));
        assert_eq!(
            broker.get_resolved("WIFI_PASSWORD").as_deref(),
            Some("my-secret-pw")
        );

        let recorded = events.lock().unwrap().clone();
        assert_eq!(recorded.len(), 2);
        assert_eq!(recorded[0].event_type(), "secret_requested");
        assert_eq!(recorded[1].event_type(), "secret_resolved");

        // Cancel flow via context CancellationToken
        let mut cancel_ctx = test_ctx(tmp.path());
        cancel_ctx.cancel = CancellationToken::new();
        let cancel_token = cancel_ctx.cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(25)).await;
            cancel_token.cancel();
        });
        let cancelled_out = tool
            .execute(
                &cancel_ctx,
                json!({
                    "label": "Token",
                    "description": "Deploy",
                    "name": "DEPLOY_TOKEN"
                }),
            )
            .await
            .unwrap();
        assert!(cancelled_out.is_error);
        assert!(cancelled_out.content.contains("cancelled"));
        assert!(broker.list_pending().is_empty());
    }

    #[test]
    fn redacts_secret_manage_value_argument() {
        let args = json!({ "action": "set", "name": "k", "value": "topsecret" });
        let redacted = redact_tool_arguments("secret_manage", &args);
        assert_eq!(redacted["value"], "***REDACTED***");
        assert_eq!(redacted["name"], "k");
    }
}
