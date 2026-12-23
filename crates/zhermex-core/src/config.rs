use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

use chrono::Utc;
use regex::Regex;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::error::{Result, ZhermexError};

static ENV_VAR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}").expect("valid regex"));

static SECRET_REF_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\$\{SECRET:([A-Za-z0-9_.-]+)\}").expect("valid regex"));

/// Interpolate `${VAR_NAME}` placeholders using environment variables.
/// Missing variables are replaced with an empty string.
pub fn interpolate_env(input: &str) -> String {
    interpolate_env_with(input, |key| std::env::var(key).ok())
}

pub fn interpolate_env_with<F>(input: &str, lookup: F) -> String
where
    F: Fn(&str) -> Option<String>,
{
    ENV_VAR_RE
        .replace_all(input, |caps: &regex::Captures<'_>| {
            let key = &caps[1];
            lookup(key).unwrap_or_default()
        })
        .into_owned()
}

/// Returns all unique secret names referenced via `${SECRET:name}` in `input`.
pub fn extract_secret_refs(input: &str) -> Vec<String> {
    let mut names = Vec::new();
    for caps in SECRET_REF_RE.captures_iter(input) {
        let name = caps[1].to_string();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// True when `input` contains at least one `${SECRET:...}` placeholder.
pub fn has_secret_refs(input: &str) -> bool {
    SECRET_REF_RE.is_match(input)
}

/// Interpolates `${SECRET:name}` first using `secrets`, then `${ENV_VAR}` using
/// `std::env::var`. Missing entries resolve to an empty string.
pub fn interpolate_env_and_secrets(input: &str, secrets: &BTreeMap<String, String>) -> String {
    interpolate_with_secrets(
        input,
        |key| std::env::var(key).ok(),
        |name| secrets.get(name).cloned(),
    )
}

/// Interpolates `${SECRET:name}` via `secret_lookup` and `${VAR_NAME}` via `env_lookup`.
/// Note: `${SECRET:...}` values are NOT re-scanned for `${ENV_VAR}` so secret
/// payloads containing literal `${...}` stay intact.
pub fn interpolate_with_secrets<FE, FS>(input: &str, env_lookup: FE, secret_lookup: FS) -> String
where
    FE: Fn(&str) -> Option<String>,
    FS: Fn(&str) -> Option<String>,
{
    if !has_secret_refs(input) {
        return interpolate_env_with(input, env_lookup);
    }
    let mut out = String::with_capacity(input.len());
    let mut last = 0;
    for m in SECRET_REF_RE.find_iter(input) {
        if m.start() > last {
            out.push_str(&interpolate_env_with(&input[last..m.start()], &env_lookup));
        }
        let raw = m.as_str();
        // Safe: matched `^${SECRET:([A-Za-z0-9_.-]+)}$`.
        let name = &raw["${SECRET:".len()..raw.len() - 1];
        if let Some(val) = secret_lookup(name) {
            out.push_str(&val);
        }
        last = m.end();
    }
    if last < input.len() {
        out.push_str(&interpolate_env_with(&input[last..], &env_lookup));
    }
    out
}

/// File-upload limits for chat attachments (issue #28).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(default)]
pub struct UploadsConfig {
    /// Maximum size of a single uploaded file.
    pub max_file_bytes: u64,
    /// Maximum number of files attached to one message.
    pub max_files_per_message: usize,
    /// Maximum combined size of all files attached to one message.
    pub max_message_total_bytes: u64,
    /// Maximum per-file size inlined as text into the LLM prompt.
    pub max_inline_text_bytes: u64,
    /// Maximum combined inlined size per message.
    pub max_inline_total_bytes: u64,
}

impl Default for UploadsConfig {
    fn default() -> Self {
        Self {
            max_file_bytes: 10 * 1024 * 1024,
            max_files_per_message: 10,
            max_message_total_bytes: 25 * 1024 * 1024,
            max_inline_text_bytes: 32 * 1024,
            max_inline_total_bytes: 64 * 1024,
        }
    }
}

/// SQLite storage retention & compaction settings (`config.yaml` -> `storage`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(default)]
pub struct StorageConfig {
    /// One-shot migration of legacy `auto_vacuum = NONE` databases to
    /// `INCREMENTAL` on open (runs a single `VACUUM`). Enabled by default;
    /// set to `false` to skip automatic migration.
    pub auto_vacuum_migrate: bool,
    pub retention: RetentionConfig,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            auto_vacuum_migrate: true,
            retention: RetentionConfig::default(),
        }
    }
}

/// Opt-in retention policy for per-profile `state.db` (disabled by default).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(default)]
pub struct RetentionConfig {
    /// Master switch; disabled by default so existing instances keep all history.
    pub enabled: bool,
    /// Delete archived sessions whose `updated_at` is older than N days.
    pub archived_sessions_days: Option<u32>,
    /// Delete non-archived sessions inactive (`updated_at`) for N days.
    pub inactive_sessions_days: Option<u32>,
    /// Purge `run_events` of finished runs older than N days (keeps `runs` and
    /// `tool_executions` intact for usage analytics).
    pub run_events_days: Option<u32>,
    /// Run `incremental_vacuum` (or full `VACUUM` if `auto_vacuum = 0`) during
    /// maintenance passes once freelist pages cross the reclaim threshold.
    pub vacuum: bool,
}

impl RetentionConfig {
    /// True if at least one retention cutoff is configured.
    pub fn has_any_cutoff(&self) -> bool {
        self.archived_sessions_days.is_some()
            || self.inactive_sessions_days.is_some()
            || self.run_events_days.is_some()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct GlobalConfig {
    pub server: ServerConfig,
    pub providers: BTreeMap<String, ProviderConfig>,
    pub notifiers: BTreeMap<String, NotifierConfig>,
    pub integrations: IntegrationsConfig,
    pub observability: ObservabilityConfig,
    pub uploads: UploadsConfig,
    pub storage: StorageConfig,
}

impl Default for GlobalConfig {
    fn default() -> Self {
        let mut providers = BTreeMap::new();
        providers.insert(
            "openrouter".to_string(),
            ProviderConfig {
                kind: ProviderKind::OpenAiCompat,
                base_url: "https://openrouter.ai/api/v1".to_string(),
                api_key: "${OPENROUTER_API_KEY}".to_string(),
                default_headers: BTreeMap::from([("X-Title".to_string(), "Zhermex".to_string())]),
                prompt_caching: PromptCachingConfig::default(),
            },
        );

        Self {
            server: ServerConfig::default(),
            providers,
            notifiers: BTreeMap::new(),
            integrations: IntegrationsConfig::default(),
            observability: ObservabilityConfig::default(),
            uploads: UploadsConfig::default(),
            storage: StorageConfig::default(),
        }
    }
}

/// Global external integrations shared across profiles (`config.yaml` -> `integrations`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(default)]
pub struct IntegrationsConfig {
    pub t3_code: T3CodeIntegrationConfig,
    pub github: GitHubIntegrationConfig,
}

impl IntegrationsConfig {
    /// True when both the code worker and code tracker connections are configured.
    pub fn is_code_configured(&self) -> bool {
        self.t3_code.is_configured() && self.github.is_configured()
    }
}

fn default_t3_public_url() -> String {
    "https://app.t3.codes".to_string()
}

/// T3 Code worker connection settings (`integrations.t3_code`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(default)]
pub struct T3CodeIntegrationConfig {
    /// Internal HTTP/RPC base URL (e.g. `http://jupiter.zrx.sh:3773`). Supports `${ENV_VAR}`.
    pub url: String,
    /// Public web app URL for clickable thread links (default `https://app.t3.codes`).
    pub public_url: String,
    /// Optional template overriding `{public_url}/threads/{environment_id}/{thread_id}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_url_template: Option<String>,
    /// Bearer token for authenticating with T3 Code. Supports `${ENV_VAR}` and `${SECRET:...}`.
    pub token: String,
}

impl Default for T3CodeIntegrationConfig {
    fn default() -> Self {
        Self {
            url: String::new(),
            public_url: default_t3_public_url(),
            thread_url_template: None,
            token: String::new(),
        }
    }
}

impl T3CodeIntegrationConfig {
    pub fn is_configured(&self) -> bool {
        !self.url.trim().is_empty() && !self.token.trim().is_empty()
    }
}

/// GitHub issue/PR tracker connection settings (`integrations.github`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(default)]
pub struct GitHubIntegrationConfig {
    /// GitHub personal access token / fine-grained token. Supports `${ENV_VAR}` and `${SECRET:...}`.
    pub token: String,
}

impl GitHubIntegrationConfig {
    pub fn is_configured(&self) -> bool {
        !self.token.trim().is_empty()
    }
}

/// True when the Code surface should be enabled for the given global and profile configs.
pub fn is_code_enabled(global: &GlobalConfig, profile: &ProfileConfig) -> bool {
    global.integrations.is_code_configured() && !profile.code.repos.is_empty()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct ObservabilityConfig {
    pub otlp: OtlpConfig,
    /// Optional per-model token pricing (USD per 1M tokens) for estimated cost analytics.
    pub model_pricing: BTreeMap<String, ModelPricing>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OtlpProtocol {
    #[default]
    #[serde(alias = "http/protobuf", alias = "http")]
    HttpProtobuf,
    Grpc,
}

impl std::fmt::Display for OtlpProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HttpProtobuf => f.write_str("http_protobuf"),
            Self::Grpc => f.write_str("grpc"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct OtlpConfig {
    pub enabled: bool,
    pub endpoint: String,
    pub protocol: OtlpProtocol,
    pub service_name: String,
    pub headers: BTreeMap<String, String>,
    pub capture_content: bool,
}

impl Default for OtlpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            endpoint: String::new(),
            protocol: OtlpProtocol::HttpProtobuf,
            service_name: "zhermex".to_string(),
            headers: BTreeMap::new(),
            capture_content: false,
        }
    }
}

impl OtlpConfig {
    pub fn resolved_endpoint(&self) -> String {
        let interpolated = interpolate_env(&self.endpoint).trim().to_string();
        if !interpolated.is_empty() {
            return interpolated;
        }
        std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT")
            .ok()
            .map(|v| v.trim().to_string())
            .unwrap_or_default()
    }

    pub fn resolved_service_name(&self) -> String {
        let interpolated = interpolate_env(&self.service_name).trim().to_string();
        if !interpolated.is_empty() {
            return interpolated;
        }
        std::env::var("OTEL_SERVICE_NAME")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "zhermex".to_string())
    }

    pub fn resolved_headers(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (k, raw_v) in &self.headers {
            let key = k.trim();
            if key.is_empty() {
                continue;
            }
            let val = interpolate_env(raw_v).trim().to_string();
            if !val.is_empty() {
                out.insert(key.to_string(), val);
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct ModelPricing {
    /// Cost in USD per 1,000,000 prompt/input tokens.
    pub input_per_million_usd: f64,
    /// Cost in USD per 1,000,000 completion/output tokens.
    pub output_per_million_usd: f64,
}

impl ModelPricing {
    pub fn estimate_cost_usd(&self, prompt_tokens: u64, completion_tokens: u64) -> f64 {
        (prompt_tokens as f64 / 1_000_000.0) * self.input_per_million_usd
            + (completion_tokens as f64 / 1_000_000.0) * self.output_per_million_usd
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LogFormat {
    #[default]
    #[serde(alias = "text")]
    Compact,
    Json,
}

impl std::fmt::Display for LogFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Compact => f.write_str("compact"),
            Self::Json => f.write_str("json"),
        }
    }
}

impl std::str::FromStr for LogFormat {
    type Err = ZhermexError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "compact" | "text" => Ok(Self::Compact),
            "json" => Ok(Self::Json),
            other => Err(ZhermexError::Config(format!(
                "invalid log_format '{other}' (expected 'compact' or 'json')"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct ServerConfig {
    pub bind: String,
    /// Optional external base URL of this Zhermex instance (e.g. `https://zhermex.example.com`).
    /// Supports `${ENV_VAR}` interpolation and falls back to `ZHERMEX_PUBLIC_URL`.
    /// Used to build clickable web links in push notifications (`link_mode: web`).
    #[serde(default)]
    pub public_url: Option<String>,
    pub cookie_secure: bool,
    pub session_ttl_days: i64,
    pub log_format: LogFormat,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1:8787".to_string(),
            public_url: None,
            cookie_secure: false,
            session_ttl_days: 30,
            log_format: LogFormat::Compact,
        }
    }
}

impl ServerConfig {
    /// Returns the normalized external base URL (without trailing `/`) if configured
    /// via `server.public_url` (with `${ENV_VAR}` interpolation) or `ZHERMEX_PUBLIC_URL`.
    /// Rejects non-`http://` / `https://` values.
    pub fn resolved_public_url(&self) -> Option<String> {
        let raw = self
            .public_url
            .as_deref()
            .map(interpolate_env)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                std::env::var("ZHERMEX_PUBLIC_URL")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })?;
        normalize_public_url(&raw)
    }
}

/// Validates and strips trailing slashes from a public base URL (`http://` or `https://`).
pub fn normalize_public_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;
    if rest.is_empty() || rest.chars().any(char::is_whitespace) {
        return None;
    }
    Some(trimmed.to_string())
}

fn percent_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    #[serde(rename = "openai_compat", alias = "open_ai_compat")]
    OpenAiCompat,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PromptCachingMode {
    /// Enable only on known compatible endpoints (safe default).
    #[default]
    Auto,
    /// Always emit the caching fields (use on compatible gateways not auto-detected).
    #[serde(alias = "always")]
    Enabled,
    /// Never emit the caching fields.
    #[serde(alias = "off", alias = "never")]
    Disabled,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct PromptCachingConfig {
    /// `prompt_cache_key` request field (OpenAI-compatible providers).
    pub prompt_cache_key: PromptCachingMode,
    /// Anthropic/OpenRouter `cache_control: {"type": "ephemeral"}` breakpoints.
    pub cache_control: PromptCachingMode,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub default_headers: BTreeMap<String, String>,
    #[serde(default)]
    pub prompt_caching: PromptCachingConfig,
}

impl ProviderConfig {
    pub fn resolved_api_key(&self) -> String {
        interpolate_env(&self.api_key)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum NotifierKind {
    Webhook,
    Apns,
}

/// Apple Push Notification service (APNs) direct configuration (`.p8` token-based auth).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(default)]
pub struct ApnsConfig {
    /// Apple Developer Team ID (10 characters, e.g. `KC74NH6SS8`). Supports `${ENV_VAR}`.
    pub team_id: String,
    /// APNs Auth Key ID (10 characters). Supports `${ENV_VAR}`.
    pub key_id: String,
    /// Target iOS app Bundle ID (`apns-topic`, e.g. `com.raphaelgc.zhermex`). Supports `${ENV_VAR}`.
    pub bundle_id: String,
    /// PKCS#8 PEM contents of the `.p8` key OR a filesystem path to the `.p8` file.
    /// Supports `${ENV_VAR}` interpolation (including literal `\n` escapes in env vars).
    pub private_key: String,
    /// Optional forced APNs environment override (`true` = sandbox, `false` = production).
    /// When `None` (default), each registered iOS device's reported environment is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<bool>,
}

/// How automatic session links attached to notifications (long runs, prompt crons) are formatted.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum NotifierLinkMode {
    /// Open the webapp (`<server.public_url>/sessions/<id>?profile=<slug>`); omitted if `public_url` is unset.
    #[default]
    Web,
    /// Open the native iOS / Desktop app directly (`zhermex://session/<id>?profile=<slug>`).
    App,
    /// Do not attach an automatic link to notifications.
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct NotifierConfig {
    pub kind: NotifierKind,
    #[serde(default = "default_http_method")]
    pub method: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body_template: Option<String>,
    #[serde(default)]
    pub link_mode: NotifierLinkMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apns: Option<ApnsConfig>,
}

impl NotifierConfig {
    /// Builds the notification deep link for a session according to `self.link_mode`.
    /// Native APNs notifications always open the iOS app, so non-`None` modes emit `zhermex://`.
    pub fn build_session_url(
        &self,
        server: &ServerConfig,
        session_id: &str,
        profile_slug: &str,
    ) -> Option<String> {
        let sid = session_id.trim();
        if sid.is_empty() {
            return None;
        }
        let encoded_sid = percent_encode_component(sid);
        let profile = profile_slug.trim();
        let query = if profile.is_empty() {
            String::new()
        } else {
            format!("?profile={}", percent_encode_component(profile))
        };

        match (self.kind, self.link_mode) {
            (_, NotifierLinkMode::None) => None,
            (NotifierKind::Apns, _) | (_, NotifierLinkMode::App) => {
                Some(format!("zhermex://session/{encoded_sid}{query}"))
            }
            (NotifierKind::Webhook, NotifierLinkMode::Web) => {
                let base = server.resolved_public_url()?;
                Some(format!("{base}/sessions/{encoded_sid}{query}"))
            }
        }
    }

    /// Builds a link to the Zhermex home / new-chat view (used for test notifications).
    pub fn build_home_url(&self, server: &ServerConfig, profile_slug: &str) -> Option<String> {
        let profile = profile_slug.trim();
        let query = if profile.is_empty() {
            String::new()
        } else {
            format!("?profile={}", percent_encode_component(profile))
        };

        match (self.kind, self.link_mode) {
            (_, NotifierLinkMode::None) => None,
            (NotifierKind::Apns, _) | (_, NotifierLinkMode::App) => {
                Some(format!("zhermex://new{query}"))
            }
            (NotifierKind::Webhook, NotifierLinkMode::Web) => {
                let base = server.resolved_public_url()?;
                Some(format!("{base}/{query}"))
            }
        }
    }
}

fn default_http_method() -> String {
    "POST".to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct ProfileConfig {
    pub model: ModelConfig,
    pub vision_model: Option<ModelConfig>,
    pub context: ContextConfig,
    pub env: BTreeMap<String, String>,
    pub tools: ToolsConfig,
    pub mcp_servers: BTreeMap<String, McpServerConfig>,
    pub notifications: ProfileNotificationsConfig,
    pub code: ProfileCodeConfig,
}

/// Per-profile code orchestration settings (`profile.yaml` -> `code`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(default)]
pub struct ProfileCodeConfig {
    pub repos: Vec<CodeRepoConfig>,
    pub max_per_run: usize,
    pub retry_after_days: u32,
    pub skip_labels: Vec<String>,
    pub tier_high_label: String,
    pub tier_low_label: String,
    pub models: CodeModelsConfig,
    pub cleanup: CodeCleanupConfig,
}

impl Default for ProfileCodeConfig {
    fn default() -> Self {
        Self {
            repos: Vec::new(),
            max_per_run: 2,
            retry_after_days: 7,
            skip_labels: vec![
                "draft".to_string(),
                "renovate".to_string(),
                "dependencies".to_string(),
                "question".to_string(),
                "wontfix".to_string(),
                "blocked".to_string(),
                "needs-info".to_string(),
                "invalid".to_string(),
                "duplicate".to_string(),
            ],
            tier_high_label: "tier:high".to_string(),
            tier_low_label: "tier:low".to_string(),
            models: CodeModelsConfig::default(),
            cleanup: CodeCleanupConfig::default(),
        }
    }
}

/// Repository mapping for code orchestration (`code.repos[]`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct CodeRepoConfig {
    /// Repository slug (`owner/name`).
    pub repo: String,
    /// Project title in the configured `CodeWorker` (e.g. T3 Code project name).
    #[serde(alias = "project", alias = "worker_project")]
    pub t3_project: String,
    /// Optional git base ref override (defaults to `origin/<default_branch>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_ref: Option<String>,
}

/// Model selection per tier (`code.models`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(default)]
pub struct CodeModelsConfig {
    pub high: String,
    pub low: String,
}

impl Default for CodeModelsConfig {
    fn default() -> Self {
        Self {
            high: "antigravity:gemini-4-neon".to_string(),
            low: "opencode:opencode-go/deepseek-v4.1-flash".to_string(),
        }
    }
}

/// Opt-in remote branch cleanup policy (`code.cleanup.mode`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CodeCleanupMode {
    Off,
    #[default]
    DryRun,
    Apply,
}

impl CodeCleanupMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::DryRun => "dry_run",
            Self::Apply => "apply",
        }
    }
}

/// Remote branch cleanup settings (`code.cleanup`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(default)]
pub struct CodeCleanupConfig {
    pub mode: CodeCleanupMode,
    pub orphan_after_days: u32,
}

impl Default for CodeCleanupConfig {
    fn default() -> Self {
        Self {
            mode: CodeCleanupMode::DryRun,
            orphan_after_days: 7,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct ModelConfig {
    pub provider: String,
    pub name: String,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
}

impl Default for ModelConfig {
    fn default() -> Self {
        Self {
            provider: "openrouter".to_string(),
            name: "anthropic/claude-sonnet-4".to_string(),
            temperature: Some(0.7),
            max_tokens: Some(8192),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct ContextConfig {
    /// Fixed compaction limit, in tokens. `None` when percent mode is active.
    pub compaction_threshold_tokens: Option<usize>,
    /// Compaction limit as a percentage of the model's context window,
    /// instead of the fixed `compaction_threshold_tokens`. Takes precedence
    /// when set (1–100); the window comes from `context_window_tokens` or the
    /// provider's reported window, falling back to the fixed threshold
    /// (default 100 000).
    pub compaction_percent: Option<u8>,
    /// Manual context-window override (tokens) for the context gauge, for
    /// providers that do not expose their models' window (`limit.context`,
    /// `context_length`, `max_model_len`). None = use the provider's reported
    /// window, else the compaction threshold.
    pub context_window_tokens: Option<usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct ToolsConfig {
    pub web_fetch: WebFetchToolConfig,
    pub web_search: WebSearchToolConfig,
    pub secrets: SecretsToolConfig,
    /// Maximum number of LLM turns in the tool-calling loop (default 50).
    /// `None` uses the built-in default.
    pub max_tool_iterations: Option<usize>,
}

/// Persistent secret store backend configured per profile (`tools.secrets`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SecretsProviderKind {
    /// Disabled (default): only runtime `request_secret` works.
    #[default]
    None,
    /// Built-in AES-256-GCM encrypted vault in the profile's `state.db`.
    Builtin,
    /// OpenBao / HashiCorp Vault KV v2 HTTP REST API sidecar.
    Openbao,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct SecretsToolConfig {
    pub provider: SecretsProviderKind,
    /// Optional master key for `builtin` (supports `${ENV_VAR}`, falls back to `ZHERMEX_SECRETS_KEY`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// OpenBao / Vault base URL (e.g. `http://127.0.0.1:8200`, supports `${ENV_VAR}`).
    #[serde(default)]
    pub url: String,
    /// OpenBao / Vault token (`X-Vault-Token`, supports `${ENV_VAR}`).
    #[serde(default)]
    pub token: String,
    /// KV v2 mount name (default `"secret"`).
    #[serde(default = "default_openbao_mount")]
    pub mount: String,
    /// Path prefix isolating this profile inside OpenBao (e.g. `"zhermex/default"`).
    #[serde(default)]
    pub path_prefix: String,
    /// Optional OpenBao / Vault namespace header (`X-Vault-Namespace`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
}

fn default_openbao_mount() -> String {
    "secret".to_string()
}

impl Default for SecretsToolConfig {
    fn default() -> Self {
        Self {
            provider: SecretsProviderKind::None,
            key: None,
            url: String::new(),
            token: String::new(),
            mount: default_openbao_mount(),
            path_prefix: String::new(),
            namespace: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WebFetchProviderKind {
    #[default]
    Builtin,
    #[serde(alias = "donsetch")]
    Command,
    None,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct WebFetchToolConfig {
    pub provider: WebFetchProviderKind,
    #[serde(alias = "donsetch_command")]
    pub command: String,
    #[serde(default, alias = "donsetch_args")]
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WebSearchProviderKind {
    None,
    #[default]
    Builtin,
    Http,
    Command,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct WebSearchToolConfig {
    pub provider: WebSearchProviderKind,
    #[serde(default = "default_get_method")]
    pub method: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body_template: Option<String>,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

fn default_get_method() -> String {
    "GET".to_string()
}

impl Default for WebSearchToolConfig {
    fn default() -> Self {
        Self {
            provider: WebSearchProviderKind::Builtin,
            method: default_get_method(),
            url: String::new(),
            headers: BTreeMap::new(),
            body_template: None,
            command: String::new(),
            args: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum McpTransport {
    Stdio,
    StreamableHttp,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct McpServerConfig {
    pub transport: McpTransport,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct ProfileNotificationsConfig {
    pub default_notifier: Option<String>,
    pub on_long_run_secs: Option<u64>,
    pub on_cron_failure: bool,
}

impl Default for ProfileNotificationsConfig {
    fn default() -> Self {
        Self {
            default_notifier: None,
            on_long_run_secs: Some(60),
            on_cron_failure: true,
        }
    }
}

impl GlobalConfig {
    pub fn load_if_exists(path: &Path) -> Result<Option<Self>> {
        if !path.exists() {
            return Ok(None);
        }

        let raw = std::fs::read_to_string(path)?;
        let mut cfg: Self = serde_yaml_ng::from_str(&raw).map_err(|e| {
            ZhermexError::Config(format!("failed to parse {}: {e}", path.display()))
        })?;

        if let Ok(bind_override) = std::env::var("ZHERMEX_BIND")
            && !bind_override.trim().is_empty()
        {
            cfg.server.bind = bind_override;
        }

        Ok(Some(cfg))
    }

    pub fn load_or_create(path: &Path) -> Result<Self> {
        if let Some(cfg) = Self::load_if_exists(path)? {
            return Ok(cfg);
        }

        let cfg = Self::default();
        cfg.save(path, None)?;
        Ok(cfg)
    }

    pub fn save(
        &self,
        path: &Path,
        backup_dir: Option<&Path>,
    ) -> Result<Option<std::path::PathBuf>> {
        save_yaml_atomic(self, path, backup_dir)
    }
}

impl ProfileConfig {
    pub fn load_or_create(path: &Path) -> Result<Self> {
        if !path.exists() {
            let cfg = Self::default();
            cfg.save(path, None)?;
            return Ok(cfg);
        }

        let raw = std::fs::read_to_string(path)?;
        serde_yaml_ng::from_str(&raw)
            .map_err(|e| ZhermexError::Config(format!("failed to parse {}: {e}", path.display())))
    }

    pub fn save(
        &self,
        path: &Path,
        backup_dir: Option<&Path>,
    ) -> Result<Option<std::path::PathBuf>> {
        save_yaml_atomic(self, path, backup_dir)
    }
}

pub fn save_yaml_atomic<T: Serialize>(
    value: &T,
    path: &Path,
    backup_dir: Option<&Path>,
) -> Result<Option<std::path::PathBuf>> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut created_backup = None;
    if path.exists()
        && let Some(backups) = backup_dir
    {
        std::fs::create_dir_all(backups)?;
        let stem = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("config.yaml");
        let stamp = Utc::now().format("%Y%m%dT%H%M%SZ");
        let backup_path = backups.join(format!("{stem}.{stamp}.bak"));
        std::fs::copy(path, &backup_path)?;
        created_backup = Some(backup_path);
    }

    let yaml = serde_yaml_ng::to_string(value)
        .map_err(|e| ZhermexError::Config(format!("failed to serialize YAML: {e}")))?;

    let tmp_path = {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config.yaml");
        path.with_file_name(format!("{name}.{}.tmp", uuid::Uuid::now_v7()))
    };
    std::fs::write(&tmp_path, yaml)?;
    std::fs::rename(&tmp_path, path)?;
    Ok(created_backup)
}

/// Computes the sorted dotted paths of keys whose values changed, were added,
/// or were removed between two JSON documents. Only key names are returned;
/// values (which may contain secrets) are never included.
pub fn diff_json_keys(before: &serde_json::Value, after: &serde_json::Value) -> Vec<String> {
    let mut keys = Vec::new();
    collect_diff_keys("", before, after, &mut keys);
    keys.sort();
    keys.dedup();
    keys
}

fn collect_diff_keys(
    prefix: &str,
    before: &serde_json::Value,
    after: &serde_json::Value,
    out: &mut Vec<String>,
) {
    if before == after {
        return;
    }
    match (before, after) {
        (serde_json::Value::Object(b_map), serde_json::Value::Object(a_map)) => {
            for (k, b_val) in b_map {
                let path = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                match a_map.get(k) {
                    Some(a_val) => collect_diff_keys(&path, b_val, a_val, out),
                    None => out.push(path),
                }
            }
            for k in a_map.keys() {
                if !b_map.contains_key(k) {
                    let path = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    out.push(path);
                }
            }
        }
        _ => {
            if !prefix.is_empty() {
                out.push(prefix.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn interpolates_env_placeholders() {
        let out = interpolate_env_with("Bearer ${TOKEN} / ${MISSING}", |key| match key {
            "TOKEN" => Some("secret123".to_string()),
            _ => None,
        });
        assert_eq!(out, "Bearer secret123 / ");
    }

    #[test]
    fn context_config_roundtrips_percent_and_window() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("profile.yaml");

        let mut cfg = ProfileConfig::default();
        cfg.context.compaction_percent = Some(70);
        cfg.context.context_window_tokens = Some(1_000_000);
        cfg.save(&path, None).unwrap();

        let reloaded = ProfileConfig::load_or_create(&path).unwrap();
        assert_eq!(reloaded.context.compaction_percent, Some(70));
        assert_eq!(reloaded.context.context_window_tokens, Some(1_000_000));

        // The JSON the web form PUTs (JSON, not YAML) also deserializes:
        // percent mode leaves the fixed threshold empty.
        let ctx: ContextConfig = serde_json::from_str(
            r#"{"compaction_threshold_tokens":null,"compaction_percent":70,"context_window_tokens":null}"#,
        )
        .unwrap();
        assert_eq!(ctx.compaction_percent, Some(70));
        assert_eq!(ctx.compaction_threshold_tokens, None);
    }

    #[test]
    fn global_config_roundtrip_and_backup() {
        let dir = tempdir().unwrap();
        let cfg_path = dir.path().join("config.yaml");
        let backup_dir = dir.path().join("backups");

        let cfg = GlobalConfig::load_or_create(&cfg_path).unwrap();
        assert_eq!(cfg.server.bind, "127.0.0.1:8787");
        assert_eq!(cfg.server.log_format, LogFormat::Compact);
        assert!(cfg_path.exists());

        let mut updated = cfg.clone();
        updated.server.session_ttl_days = 14;
        updated.server.log_format = LogFormat::Json;
        updated.save(&cfg_path, Some(&backup_dir)).unwrap();

        let reloaded = GlobalConfig::load_or_create(&cfg_path).unwrap();
        assert_eq!(reloaded.server.session_ttl_days, 14);
        assert_eq!(reloaded.server.log_format, LogFormat::Json);
        assert_eq!(std::fs::read_dir(&backup_dir).unwrap().count(), 1);
    }

    #[test]
    fn log_format_parsing_and_legacy_yaml_default() {
        assert_eq!("compact".parse::<LogFormat>().unwrap(), LogFormat::Compact);
        assert_eq!("text".parse::<LogFormat>().unwrap(), LogFormat::Compact);
        assert_eq!("JSON".parse::<LogFormat>().unwrap(), LogFormat::Json);
        assert!("xml".parse::<LogFormat>().is_err());

        let legacy_yaml = r#"
server:
  bind: "127.0.0.1:8787"
  cookie_secure: false
  session_ttl_days: 30
"#;
        let parsed: GlobalConfig = serde_yaml_ng::from_str(legacy_yaml).unwrap();
        assert_eq!(parsed.server.log_format, LogFormat::Compact);

        let text_alias_yaml = r#"
server:
  log_format: text
"#;
        let parsed: GlobalConfig = serde_yaml_ng::from_str(text_alias_yaml).unwrap();
        assert_eq!(parsed.server.log_format, LogFormat::Compact);

        let json_yaml = r#"
server:
  log_format: json
"#;
        let parsed: GlobalConfig = serde_yaml_ng::from_str(json_yaml).unwrap();
        assert_eq!(parsed.server.log_format, LogFormat::Json);
    }

    #[test]
    fn observability_config_defaults_and_yaml_parsing() {
        let default_cfg = GlobalConfig::default();
        assert!(!default_cfg.observability.otlp.enabled);
        assert_eq!(
            default_cfg.observability.otlp.protocol,
            OtlpProtocol::HttpProtobuf
        );
        assert_eq!(default_cfg.observability.otlp.service_name, "zhermex");
        assert!(!default_cfg.observability.otlp.capture_content);
        assert!(default_cfg.observability.model_pricing.is_empty());

        let yaml = r#"
observability:
  otlp:
    enabled: true
    endpoint: "${OTEL_EXPORTER_OTLP_ENDPOINT}"
    protocol: grpc
    service_name: "zhermex-prod"
    headers:
      Authorization: "Bearer ${OTEL_EXPORTER_OTLP_AUTH}"
    capture_content: false
  model_pricing:
    "anthropic/claude-sonnet-4":
      input_per_million_usd: 3.0
      output_per_million_usd: 15.0
"#;
        let parsed: GlobalConfig = serde_yaml_ng::from_str(yaml).unwrap();
        assert!(parsed.observability.otlp.enabled);
        assert_eq!(parsed.observability.otlp.protocol, OtlpProtocol::Grpc);
        assert_eq!(parsed.observability.otlp.service_name, "zhermex-prod");
        assert!(!parsed.observability.otlp.capture_content);
        assert_eq!(
            parsed
                .observability
                .otlp
                .headers
                .get("Authorization")
                .map(String::as_str),
            Some("Bearer ${OTEL_EXPORTER_OTLP_AUTH}")
        );
        let pricing = parsed
            .observability
            .model_pricing
            .get("anthropic/claude-sonnet-4")
            .unwrap();
        let cost = pricing.estimate_cost_usd(500_000, 100_000);
        assert!((cost - 3.0).abs() < 1e-9);
    }

    #[test]
    fn uploads_config_defaults_and_yaml_override() {
        let d = UploadsConfig::default();
        assert_eq!(d.max_file_bytes, 10 * 1024 * 1024);
        assert_eq!(d.max_files_per_message, 10);
        assert_eq!(d.max_message_total_bytes, 25 * 1024 * 1024);
        assert_eq!(d.max_inline_text_bytes, 32 * 1024);
        assert_eq!(d.max_inline_total_bytes, 64 * 1024);

        // Missing `uploads` key in an existing config falls back to defaults.
        let parsed: GlobalConfig =
            serde_yaml_ng::from_str("server:\n  bind: 127.0.0.1:8787\n").unwrap();
        assert_eq!(parsed.uploads, UploadsConfig::default());

        let yaml = r#"
uploads:
  max_file_bytes: 2048
  max_files_per_message: 3
  max_message_total_bytes: 4096
  max_inline_text_bytes: 128
  max_inline_total_bytes: 256
"#;
        let parsed: GlobalConfig = serde_yaml_ng::from_str(yaml).unwrap();
        assert_eq!(parsed.uploads.max_file_bytes, 2048);
        assert_eq!(parsed.uploads.max_files_per_message, 3);
        assert_eq!(parsed.uploads.max_message_total_bytes, 4096);
        assert_eq!(parsed.uploads.max_inline_text_bytes, 128);
        assert_eq!(parsed.uploads.max_inline_total_bytes, 256);
    }

    #[test]
    fn content_part_attachment_serde_roundtrip() {
        use crate::traits::ContentPart;

        let part = ContentPart::Attachment {
            id: "att_1".to_string(),
            filename: "report.pdf".to_string(),
            mime_type: "application/pdf".to_string(),
            size_bytes: 12_345,
        };
        let json = serde_json::to_string(&part).unwrap();
        assert!(json.contains(r#""type":"attachment""#));
        let ContentPart::Attachment {
            id,
            filename,
            mime_type,
            size_bytes,
        } = serde_json::from_str::<ContentPart>(&json).unwrap()
        else {
            panic!("round-trip did not yield an Attachment");
        };
        assert_eq!(id, "att_1");
        assert_eq!(filename, "report.pdf");
        assert_eq!(mime_type, "application/pdf");
        assert_eq!(size_bytes, 12_345);
    }

    #[test]
    fn diff_json_keys_tracks_nested_changes_without_values() {
        let before = serde_json::json!({
            "providers": {
                "openai": { "api_key": "sk-old-secret", "model": "gpt-4o" }
            },
            "removed": true,
            "unchanged": "same"
        });
        let after = serde_json::json!({
            "providers": {
                "openai": { "api_key": "sk-new-secret", "model": "gpt-4o" }
            },
            "added": { "nested": "value-secret" },
            "unchanged": "same"
        });

        let keys = diff_json_keys(&before, &after);
        assert_eq!(keys, vec!["added", "providers.openai.api_key", "removed"]);
        let joined = keys.join(",");
        assert!(!joined.contains("sk-old-secret"));
        assert!(!joined.contains("sk-new-secret"));
        assert!(!joined.contains("value-secret"));
    }

    #[test]
    fn save_yaml_atomic_returns_backup_path() {
        let dir = tempdir().unwrap();
        let cfg_path = dir.path().join("config.yaml");
        let backup_dir = dir.path().join("backups");

        let cfg = GlobalConfig::default();
        // Initial save: file does not exist yet -> no backup created.
        assert!(cfg.save(&cfg_path, Some(&backup_dir)).unwrap().is_none());

        // Second save: existing file backed up -> returns Some(backup_path).
        let backup = cfg.save(&cfg_path, Some(&backup_dir)).unwrap();
        let backup_path = backup.expect("expected backup path on overwrite");
        assert!(backup_path.is_file());
        assert!(backup_path.starts_with(&backup_dir));
    }

    #[test]
    fn storage_retention_defaults_disabled_and_parses_yaml() {
        let def = GlobalConfig::default();
        assert!(def.storage.auto_vacuum_migrate);
        assert!(!def.storage.retention.enabled);
        assert_eq!(def.storage.retention.archived_sessions_days, None);
        assert_eq!(def.storage.retention.inactive_sessions_days, None);
        assert_eq!(def.storage.retention.run_events_days, None);
        assert!(!def.storage.retention.vacuum);

        let yaml = r#"
storage:
  auto_vacuum_migrate: false
  retention:
    enabled: true
    archived_sessions_days: 30
    inactive_sessions_days: 90
    run_events_days: 7
    vacuum: true
"#;
        let parsed: GlobalConfig = serde_yaml_ng::from_str(yaml).unwrap();
        assert!(!parsed.storage.auto_vacuum_migrate);
        assert!(parsed.storage.retention.enabled);
        assert_eq!(parsed.storage.retention.archived_sessions_days, Some(30));
        assert_eq!(parsed.storage.retention.inactive_sessions_days, Some(90));
        assert_eq!(parsed.storage.retention.run_events_days, Some(7));
        assert!(parsed.storage.retention.vacuum);
    }

    #[test]
    fn notifier_link_mode_builds_web_app_and_none_urls() {
        let yaml = r#"
server:
  public_url: "https://zhermex.example.com///"
notifiers:
  web_default:
    kind: webhook
    url: "https://example.invalid/hook"
  bark_app:
    kind: webhook
    url: "https://api.day.app/secret"
    link_mode: app
  silent:
    kind: webhook
    url: "https://example.invalid/hook"
    link_mode: none
"#;
        let parsed: GlobalConfig = serde_yaml_ng::from_str(yaml).unwrap();
        assert_eq!(
            parsed.notifiers["web_default"].link_mode,
            NotifierLinkMode::Web
        );
        assert_eq!(
            parsed.notifiers["bark_app"].link_mode,
            NotifierLinkMode::App
        );
        assert_eq!(parsed.notifiers["silent"].link_mode, NotifierLinkMode::None);

        assert_eq!(
            parsed.notifiers["web_default"].build_session_url(&parsed.server, "sess_1", "perso"),
            Some("https://zhermex.example.com/sessions/sess_1?profile=perso".to_string())
        );
        assert_eq!(
            parsed.notifiers["bark_app"].build_session_url(&parsed.server, "sess_1", "perso"),
            Some("zhermex://session/sess_1?profile=perso".to_string())
        );
        assert_eq!(
            parsed.notifiers["silent"].build_session_url(&parsed.server, "sess_1", "perso"),
            None
        );

        // Missing or invalid public_url omits web links while keeping app links working.
        let mut no_public = parsed.server.clone();
        no_public.public_url = Some("javascript:alert(1)".to_string());
        assert_eq!(
            parsed.notifiers["web_default"].build_session_url(&no_public, "sess_1", "default"),
            None
        );
        assert_eq!(
            parsed.notifiers["bark_app"].build_session_url(&no_public, "sess_1", "default"),
            Some("zhermex://session/sess_1?profile=default".to_string())
        );
    }

    #[test]
    fn apns_notifier_parses_without_webhook_url_and_builds_app_links() {
        let yaml = r#"
notifiers:
  ios:
    kind: apns
    apns:
      team_id: "KC74NH6SS8"
      key_id: "${APNS_KEY_ID}"
      bundle_id: "com.raphaelgc.zhermex"
      private_key: "${APNS_PRIVATE_KEY}"
  ios_silent:
    kind: apns
    link_mode: none
    apns:
      team_id: "KC74NH6SS8"
      key_id: "KEY1234567"
      bundle_id: "com.raphaelgc.zhermex"
      private_key: "/etc/zhermex/AuthKey.p8"
      sandbox: true
"#;
        let parsed: GlobalConfig = serde_yaml_ng::from_str(yaml).unwrap();
        let ios = &parsed.notifiers["ios"];
        assert_eq!(ios.kind, NotifierKind::Apns);
        assert!(ios.url.is_empty());
        let apns = ios.apns.as_ref().unwrap();
        assert_eq!(apns.team_id, "KC74NH6SS8");
        assert_eq!(apns.key_id, "${APNS_KEY_ID}");
        assert_eq!(apns.bundle_id, "com.raphaelgc.zhermex");
        assert_eq!(apns.sandbox, None);
        assert_eq!(
            ios.build_session_url(&parsed.server, "sess_1", "perso"),
            Some("zhermex://session/sess_1?profile=perso".to_string())
        );
        assert_eq!(
            ios.build_home_url(&parsed.server, "perso"),
            Some("zhermex://new?profile=perso".to_string())
        );

        let silent = &parsed.notifiers["ios_silent"];
        assert_eq!(silent.apns.as_ref().unwrap().sandbox, Some(true));
        assert_eq!(
            silent.build_session_url(&parsed.server, "sess_1", "perso"),
            None
        );
    }

    #[test]
    fn interpolates_secret_and_env_refs_without_double_expansion() {
        let input = "Bearer ${SECRET:api_token} / ${ENV_HOST} / ${SECRET:has_braces}";
        assert_eq!(
            extract_secret_refs(input),
            vec!["api_token".to_string(), "has_braces".to_string()]
        );
        let resolved = interpolate_with_secrets(
            input,
            |k| match k {
                "ENV_HOST" => Some("example.com".to_string()),
                "SHOULD_NOT_EXPAND" => Some("LEAKED".to_string()),
                _ => None,
            },
            |s| match s {
                "api_token" => Some("tok-123".to_string()),
                "has_braces" => Some("${SHOULD_NOT_EXPAND}".to_string()),
                _ => None,
            },
        );
        assert_eq!(
            resolved,
            "Bearer tok-123 / example.com / ${SHOULD_NOT_EXPAND}"
        );
    }

    #[test]
    fn parses_profile_secrets_config() {
        let yaml = r#"
tools:
  secrets:
    provider: openbao
    url: "http://127.0.0.1:8200"
    token: "${OPENBAO_TOKEN}"
    mount: "kv"
    path_prefix: "zhermex/perso"
    namespace: "home"
"#;
        let parsed: ProfileConfig = serde_yaml_ng::from_str(yaml).unwrap();
        assert_eq!(parsed.tools.secrets.provider, SecretsProviderKind::Openbao);
        assert_eq!(parsed.tools.secrets.url, "http://127.0.0.1:8200");
        assert_eq!(parsed.tools.secrets.token, "${OPENBAO_TOKEN}");
        assert_eq!(parsed.tools.secrets.mount, "kv");
        assert_eq!(parsed.tools.secrets.path_prefix, "zhermex/perso");
        assert_eq!(parsed.tools.secrets.namespace.as_deref(), Some("home"));
    }

    #[test]
    fn parses_provider_prompt_caching_config_with_safe_auto_default() {
        let legacy: GlobalConfig = serde_yaml_ng::from_str(
            r#"
providers:
  local:
    kind: openai_compat
    base_url: "http://127.0.0.1:8080/v1"
"#,
        )
        .unwrap();
        assert_eq!(
            legacy.providers["local"].prompt_caching.prompt_cache_key,
            PromptCachingMode::Auto
        );
        assert_eq!(
            legacy.providers["local"].prompt_caching.cache_control,
            PromptCachingMode::Auto
        );

        let configured: GlobalConfig = serde_yaml_ng::from_str(
            r#"
providers:
  gateway:
    kind: openai_compat
    base_url: "https://gateway.example.com/v1"
    prompt_caching:
      prompt_cache_key: enabled
      cache_control: disabled
"#,
        )
        .unwrap();
        assert_eq!(
            configured.providers["gateway"]
                .prompt_caching
                .prompt_cache_key,
            PromptCachingMode::Enabled
        );
        assert_eq!(
            configured.providers["gateway"].prompt_caching.cache_control,
            PromptCachingMode::Disabled
        );
    }
}
