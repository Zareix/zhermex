use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD as BASE64_STD, URL_SAFE_NO_PAD};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zhermex_core::config::{ApnsConfig, interpolate_env};
use zhermex_core::traits::Notification;
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::{ApnsDeviceRecord, ApnsEnvironment, GlobalStore, ProfileAvatar};

const APNS_PRODUCTION_BASE: &str = "https://api.push.apple.com";
const APNS_SANDBOX_BASE: &str = "https://api.sandbox.push.apple.com";
const APNS_TIMEOUT_SECS: u64 = 15;
/// Apple rejects provider JWTs older than 60 min and rate-limits frequent re-issuance.
const JWT_CACHE_TTL_SECS: u64 = 50 * 60;
const APNS_MAX_PAYLOAD_BYTES: usize = 4096;

static APNS_HTTP_CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .build()
        .expect("failed to build shared APNs HTTP client")
});

static JWT_CACHE: LazyLock<Mutex<HashMap<String, CachedJwt>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone)]
struct CachedJwt {
    token: String,
    issued_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApnsPushType {
    Alert,
    LiveActivity,
    Background,
}

impl ApnsPushType {
    pub fn as_header_value(self) -> &'static str {
        match self {
            Self::Alert => "alert",
            Self::LiveActivity => "liveactivity",
            Self::Background => "background",
        }
    }

    pub fn default_priority(self) -> &'static str {
        match self {
            Self::Alert | Self::LiveActivity => "10",
            Self::Background => "5",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApnsSendOutcome {
    Sent,
    Unregistered { status: u16, reason: String },
}

#[derive(Debug, Deserialize)]
struct ApnsErrorBody {
    #[serde(default)]
    reason: String,
}

#[derive(Debug, Clone)]
pub struct ResolvedApnsConfig {
    pub team_id: String,
    pub key_id: String,
    pub bundle_id: String,
    pub pkcs8_der: Vec<u8>,
    pub sandbox_override: Option<bool>,
    cache_key: String,
}

impl ResolvedApnsConfig {
    pub fn resolve(cfg: &ApnsConfig) -> Result<Self> {
        let team_id = interpolate_env(&cfg.team_id).trim().to_string();
        if team_id.is_empty() {
            return Err(ZhermexError::Config(
                "APNs team_id is empty (check config.yaml or env var interpolation)".to_string(),
            ));
        }
        let key_id = interpolate_env(&cfg.key_id).trim().to_string();
        if key_id.is_empty() {
            return Err(ZhermexError::Config(
                "APNs key_id is empty (check config.yaml or env var interpolation)".to_string(),
            ));
        }
        let bundle_id = interpolate_env(&cfg.bundle_id).trim().to_string();
        if bundle_id.is_empty() {
            return Err(ZhermexError::Config(
                "APNs bundle_id is empty (check config.yaml or env var interpolation)".to_string(),
            ));
        }
        let raw_key = interpolate_env(&cfg.private_key);
        let pkcs8_der = load_pkcs8_der(&raw_key)?;

        // Validate the key early so invalid PEM / wrong curve fails with a clear Config error.
        let rng = SystemRandom::new();
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &pkcs8_der, &rng).map_err(
            |e| ZhermexError::Config(format!("invalid APNs .p8 ECDSA P-256 private key: {e}")),
        )?;

        let key_fp = hex::encode(Sha256::digest(&pkcs8_der));
        let cache_key = format!("{team_id}:{key_id}:{key_fp}");

        Ok(Self {
            team_id,
            key_id,
            bundle_id,
            pkcs8_der,
            sandbox_override: cfg.sandbox,
            cache_key,
        })
    }

    pub fn bearer_jwt(&self) -> Result<String> {
        {
            let cache = JWT_CACHE.lock().expect("APNs JWT cache mutex poisoned");
            if let Some(entry) = cache.get(&self.cache_key)
                && entry.issued_at.elapsed() < Duration::from_secs(JWT_CACHE_TTL_SECS)
            {
                return Ok(entry.token.clone());
            }
        }

        let iat = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| ZhermexError::Tool(format!("system clock before unix epoch: {e}")))?
            .as_secs();
        let token = sign_apns_jwt(&self.team_id, &self.key_id, &self.pkcs8_der, iat)?;

        let mut cache = JWT_CACHE.lock().expect("APNs JWT cache mutex poisoned");
        cache.insert(
            self.cache_key.clone(),
            CachedJwt {
                token: token.clone(),
                issued_at: Instant::now(),
            },
        );
        Ok(token)
    }

    pub fn base_url_for(&self, device_env: ApnsEnvironment) -> &'static str {
        let is_sandbox = match self.sandbox_override {
            Some(forced) => forced,
            None => device_env == ApnsEnvironment::Sandbox,
        };
        if is_sandbox {
            APNS_SANDBOX_BASE
        } else {
            APNS_PRODUCTION_BASE
        }
    }
}

/// Loads PKCS#8 DER bytes from either inline PEM content (supporting `\n`-escaped env vars)
/// or a filesystem path pointing to a `.p8` file.
pub fn load_pkcs8_der(raw: &str) -> Result<Vec<u8>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ZhermexError::Config(
            "APNs private_key is empty (provide .p8 PEM contents or file path)".to_string(),
        ));
    }

    let pem_text = if trimmed.contains("-----BEGIN") {
        trimmed.replace("\\n", "\n")
    } else {
        let path = Path::new(trimmed);
        std::fs::read_to_string(path).map_err(|e| {
            ZhermexError::Config(format!(
                "failed to read APNs private key file '{}': {e}",
                path.display()
            ))
        })?
    };

    parse_pkcs8_pem(&pem_text)
}

pub fn parse_pkcs8_pem(pem: &str) -> Result<Vec<u8>> {
    let mut b64 = String::new();
    let mut in_block = false;
    for line in pem.lines() {
        let line = line.trim();
        if line.starts_with("-----BEGIN ") && line.ends_with("-----") {
            in_block = true;
            continue;
        }
        if line.starts_with("-----END ") && line.ends_with("-----") {
            break;
        }
        if in_block && !line.is_empty() {
            b64.push_str(line);
        }
    }
    if b64.is_empty() {
        return Err(ZhermexError::Config(
            "APNs private_key does not contain a valid PEM block".to_string(),
        ));
    }
    BASE64_STD
        .decode(b64.as_bytes())
        .map_err(|e| ZhermexError::Config(format!("failed to decode APNs .p8 PEM base64: {e}")))
}

/// Signs an APNs provider authentication JWT (ES256 / P-256).
pub fn sign_apns_jwt(team_id: &str, key_id: &str, pkcs8_der: &[u8], iat: u64) -> Result<String> {
    let header = json!({ "alg": "ES256", "kid": key_id });
    let claims = json!({ "iss": team_id, "iat": iat });
    let header_b64 = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&header)
            .map_err(|e| ZhermexError::Tool(format!("JWT header encode failed: {e}")))?,
    );
    let claims_b64 = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&claims)
            .map_err(|e| ZhermexError::Tool(format!("JWT claims encode failed: {e}")))?,
    );
    let signing_input = format!("{header_b64}.{claims_b64}");

    let rng = SystemRandom::new();
    let key_pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8_der, &rng)
        .map_err(|e| ZhermexError::Config(format!("invalid APNs PKCS#8 key: {e}")))?;
    let sig = key_pair
        .sign(&rng, signing_input.as_bytes())
        .map_err(|e| ZhermexError::Tool(format!("APNs JWT signing failed: {e}")))?;
    let sig_b64 = URL_SAFE_NO_PAD.encode(sig.as_ref());

    Ok(format!("{signing_input}.{sig_b64}"))
}

/// Builds an APNs alert payload guaranteed to fit within Apple's 4096-byte payload limit.
pub fn build_alert_payload(msg: &Notification) -> Value {
    let group = msg
        .group
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Zhermex");
    let url = msg.url.as_deref().map(str::trim).filter(|s| !s.is_empty());

    let title = truncate_utf8(&msg.title, 256);
    let mut body = msg.body.clone();

    let build = |title_str: &str, body_str: &str| {
        let mut payload = json!({
            "aps": {
                "alert": {
                    "title": title_str,
                    "body": body_str,
                },
                "sound": "default",
                "thread-id": group,
            }
        });
        if let Some(u) = url {
            payload["url"] = json!(u);
        }
        payload
    };

    let mut payload = build(&title, &body);
    let mut encoded_len = serde_json::to_vec(&payload).map(|v| v.len()).unwrap_or(0);
    if encoded_len > APNS_MAX_PAYLOAD_BYTES {
        // Shrink body cleanly at char boundaries until the serialized JSON fits within 4096 bytes.
        let mut max_bytes = body
            .len()
            .saturating_sub(encoded_len - APNS_MAX_PAYLOAD_BYTES + 16);
        loop {
            body = truncate_utf8_with_ellipsis(&msg.body, max_bytes);
            payload = build(&title, &body);
            encoded_len = serde_json::to_vec(&payload).map(|v| v.len()).unwrap_or(0);
            if encoded_len <= APNS_MAX_PAYLOAD_BYTES || max_bytes == 0 {
                break;
            }
            max_bytes = max_bytes.saturating_sub((encoded_len - APNS_MAX_PAYLOAD_BYTES).max(32));
        }
    }

    payload
}

fn truncate_utf8(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    input[..end].to_string()
}

fn truncate_utf8_with_ellipsis(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_string();
    }
    if max_bytes <= 3 {
        return String::new();
    }
    let prefix = truncate_utf8(input, max_bytes - 3);
    format!("{prefix}…")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveActivityPhase {
    Thinking,
    Tool,
    Streaming,
    Completed,
    Failed,
    Cancelled,
}

/// Static attributes of a run Live Activity, shared with the iOS widget extension.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunActivityAttributes {
    pub session_id: String,
    pub profile_slug: String,
    #[serde(default)]
    pub run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<ProfileAvatar>,
    pub started_at: f64,
}

/// Dynamic content state pushed to a run Live Activity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunActivityContentState {
    pub phase: LiveActivityPhase,
    #[serde(default)]
    pub session_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_tool: Option<String>,
    pub step_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_state: Option<String>,
}

/// Alert attached to a Live Activity `update` push (ActivityKit ignores alerts on `end`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveActivityAlert {
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveActivityPushEvent {
    Start,
    Update,
    End,
}

impl LiveActivityPushEvent {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Update => "update",
            Self::End => "end",
        }
    }
}

/// Topic required by APNs for Live Activity pushes (`<bundle_id>.push-type.liveactivity`).
pub fn live_activity_topic(bundle_id: &str) -> String {
    format!("{}.push-type.liveactivity", bundle_id.trim())
}

/// Validates and normalizes an ActivityKit push token sent by the iOS app.
pub fn normalize_live_activity_token(raw: &str) -> Result<String> {
    let normalized: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if normalized.len() < 32
        || normalized.len() > 512
        || !normalized.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(ZhermexError::Validation(
            "activity_push_token must be a 32-512 character hex string".to_string(),
        ));
    }
    Ok(normalized)
}

/// Builds an APNs Live Activity payload (`start`, `update` or `end`).
pub fn build_live_activity_payload(
    event: LiveActivityPushEvent,
    attributes: Option<&RunActivityAttributes>,
    state: &RunActivityContentState,
    timestamp: i64,
    dismissal_date: Option<i64>,
    alert: Option<&LiveActivityAlert>,
) -> Value {
    let mut aps = json!({
        "timestamp": timestamp,
        "event": event.as_str(),
        "content-state": state,
    });
    if event == LiveActivityPushEvent::Start
        && let Some(attributes) = attributes
    {
        aps["attributes-type"] = json!("RunActivityAttributes");
        aps["attributes"] = serde_json::to_value(attributes).unwrap_or(Value::Null);
    }
    if event == LiveActivityPushEvent::End
        && let Some(dismissal_date) = dismissal_date
    {
        aps["dismissal-date"] = json!(dismissal_date);
    }
    // ActivityKit only honours alert/sound on `update` pushes, never on `end`.
    if event == LiveActivityPushEvent::Update
        && let Some(alert) = alert
    {
        aps["alert"] = json!({
            "title": truncate_utf8(&alert.title, 256),
            "body": truncate_utf8(&alert.body, 512),
        });
        aps["sound"] = json!("default");
    }
    json!({ "aps": aps })
}

/// Sends a single APNs HTTP/2 push request. Reusable for both alert pushes and Live Activities.
pub async fn send_push_raw(
    resolved: &ResolvedApnsConfig,
    base_url: &str,
    device_token: &str,
    push_type: ApnsPushType,
    topic_override: Option<&str>,
    payload: &Value,
) -> Result<ApnsSendOutcome> {
    let jwt = resolved.bearer_jwt()?;
    let topic = topic_override.unwrap_or(&resolved.bundle_id);
    let url = format!("{}/3/device/{device_token}", base_url.trim_end_matches('/'));

    let mut headers = HeaderMap::new();
    headers.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("bearer {jwt}"))
            .map_err(|e| ZhermexError::Tool(format!("invalid APNs auth header: {e}")))?,
    );
    headers.insert(
        "apns-topic",
        HeaderValue::from_str(topic)
            .map_err(|e| ZhermexError::Config(format!("invalid APNs topic '{topic}': {e}")))?,
    );
    headers.insert(
        "apns-push-type",
        HeaderValue::from_static(push_type.as_header_value()),
    );
    headers.insert(
        "apns-priority",
        HeaderValue::from_static(push_type.default_priority()),
    );
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));

    let body = serde_json::to_vec(payload)
        .map_err(|e| ZhermexError::Tool(format!("APNs payload serialize failed: {e}")))?;

    let resp = APNS_HTTP_CLIENT
        .post(&url)
        .timeout(Duration::from_secs(APNS_TIMEOUT_SECS))
        .headers(headers)
        .body(body)
        .send()
        .await
        .map_err(|e| ZhermexError::Tool(format!("APNs request failed: {}", e.without_url())))?;

    let status = resp.status();
    if status.is_success() {
        return Ok(ApnsSendOutcome::Sent);
    }

    let status_code = status.as_u16();
    let err_text = resp.text().await.unwrap_or_default();
    let reason = serde_json::from_str::<ApnsErrorBody>(&err_text)
        .ok()
        .map(|b| b.reason)
        .filter(|r| !r.is_empty())
        .unwrap_or_else(|| err_text.chars().take(200).collect());

    if status_code == 410 || reason == "Unregistered" || reason == "BadDeviceToken" {
        return Ok(ApnsSendOutcome::Unregistered {
            status: status_code,
            reason,
        });
    }

    Err(ZhermexError::Tool(format!(
        "APNs returned HTTP {status_code}: {reason}"
    )))
}

/// Sends a Live Activity push (`apns-push-type: liveactivity`) to one activity push token.
pub async fn send_live_activity_push(
    resolved: &ResolvedApnsConfig,
    base_url: &str,
    activity_push_token: &str,
    payload: &Value,
) -> Result<ApnsSendOutcome> {
    let topic = live_activity_topic(&resolved.bundle_id);
    send_push_raw(
        resolved,
        base_url,
        activity_push_token,
        ApnsPushType::LiveActivity,
        Some(&topic),
        payload,
    )
    .await
}

/// Sends an alert notification to all iOS devices registered by `user_id`.
/// Prunes stale/unregistered tokens (`410 Unregistered` / `BadDeviceToken`) automatically.
pub async fn send_alert_to_user(
    cfg: &ApnsConfig,
    store: &GlobalStore,
    user_id: &str,
    msg: &Notification,
) -> Result<u16> {
    let resolved = ResolvedApnsConfig::resolve(cfg)?;
    let devices = store.list_apns_devices_for_user(user_id)?;
    if devices.is_empty() {
        return Err(ZhermexError::Tool(
            "no iOS devices registered for APNs (open the Zhermex iOS app and allow notifications)"
                .to_string(),
        ));
    }
    send_alert_to_devices(&resolved, store, &devices, msg, None).await
}

async fn send_alert_to_devices(
    resolved: &ResolvedApnsConfig,
    store: &GlobalStore,
    devices: &[ApnsDeviceRecord],
    msg: &Notification,
    base_url_override: Option<&str>,
) -> Result<u16> {
    let payload = build_alert_payload(msg);
    let mut delivered = 0usize;
    let mut last_err: Option<ZhermexError> = None;

    for device in devices {
        let base_url =
            base_url_override.unwrap_or_else(|| resolved.base_url_for(device.environment));
        match send_push_raw(
            resolved,
            base_url,
            &device.device_token,
            ApnsPushType::Alert,
            None,
            &payload,
        )
        .await
        {
            Ok(ApnsSendOutcome::Sent) => {
                delivered += 1;
            }
            Ok(ApnsSendOutcome::Unregistered { status, reason }) => {
                let _ = store.delete_apns_device_by_token(&device.device_token);
                tracing::info!(
                    event = "apns.device_pruned",
                    device_id = %device.id,
                    user_id = %device.user_id,
                    status,
                    reason = %reason,
                    "apns.device_pruned"
                );
                last_err = Some(ZhermexError::Tool(format!(
                    "APNs device unregistered (HTTP {status}: {reason}); stale token removed"
                )));
            }
            Err(err) => {
                tracing::warn!(
                    event = "apns.delivery_failed",
                    device_id = %device.id,
                    user_id = %device.user_id,
                    error = %err,
                    "apns.delivery_failed"
                );
                last_err = Some(err);
            }
        }
    }

    if delivered > 0 {
        Ok(200)
    } else {
        Err(last_err.unwrap_or_else(|| {
            ZhermexError::Tool("failed to deliver APNs notification".to_string())
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{ECDSA_P256_SHA256_FIXED, KeyPair, UnparsedPublicKey};
    use tempfile::tempdir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use zhermex_storage::UserRole;

    fn generate_test_p8_pem() -> (String, Vec<u8>) {
        let rng = SystemRandom::new();
        let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let der = doc.as_ref().to_vec();
        let b64 = BASE64_STD.encode(&der);
        let pem = format!("-----BEGIN PRIVATE KEY-----\n{b64}\n-----END PRIVATE KEY-----\n");
        (pem, der)
    }

    #[test]
    fn loads_pem_inline_escaped_and_from_file_and_signs_valid_es256_jwt() {
        let (pem, der) = generate_test_p8_pem();

        // Inline PEM
        assert_eq!(load_pkcs8_der(&pem).unwrap(), der);

        // Single-line \n escaped PEM (common in .env files)
        let escaped = pem.replace('\n', "\\n");
        assert_eq!(load_pkcs8_der(&escaped).unwrap(), der);

        // File path
        let dir = tempdir().unwrap();
        let path = dir.path().join("AuthKey_TEST.p8");
        std::fs::write(&path, &pem).unwrap();
        assert_eq!(load_pkcs8_der(path.to_str().unwrap()).unwrap(), der);

        // Sign JWT and verify with the matching public key
        let jwt = sign_apns_jwt("KC74NH6SS8", "KEY1234567", &der, 1_700_000_000).unwrap();
        let parts: Vec<&str> = jwt.split('.').collect();
        assert_eq!(parts.len(), 3);

        let header: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
        assert_eq!(header["alg"], "ES256");
        assert_eq!(header["kid"], "KEY1234567");

        let claims: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(claims["iss"], "KC74NH6SS8");
        assert_eq!(claims["iat"], 1_700_000_000);

        let rng = SystemRandom::new();
        let kp = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der, &rng).unwrap();
        let pub_key = UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, kp.public_key().as_ref());
        let sig_bytes = URL_SAFE_NO_PAD.decode(parts[2]).unwrap();
        let signing_input = format!("{}.{}", parts[0], parts[1]);
        pub_key
            .verify(signing_input.as_bytes(), &sig_bytes)
            .unwrap();
    }

    #[test]
    fn build_alert_payload_truncates_oversized_utf8_body_within_apns_limit() {
        let msg = Notification {
            title: "Long output".to_string(),
            body: "é".repeat(3000),
            url: Some("zhermex://session/sess_1?profile=default".to_string()),
            group: Some("Zhermex Crons".to_string()),
        };
        let payload = build_alert_payload(&msg);
        let bytes = serde_json::to_vec(&payload).unwrap();
        assert!(
            bytes.len() <= APNS_MAX_PAYLOAD_BYTES,
            "payload too large: {} bytes",
            bytes.len()
        );
        assert_eq!(payload["aps"]["thread-id"], "Zhermex Crons");
        assert_eq!(payload["url"], "zhermex://session/sess_1?profile=default");
    }

    #[tokio::test]
    async fn send_alert_delivers_and_prunes_410_unregistered_devices() {
        let (pem, _) = generate_test_p8_pem();
        let dir = tempdir().unwrap();
        let store = GlobalStore::open(&dir.path().join("global.db")).unwrap();
        let (user, _) = store
            .create_user_with_default_profile("u", "secret123", UserRole::Admin, "default", "D")
            .unwrap();

        let good_token = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let dead_token = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        store
            .upsert_apns_device(
                &user.id,
                good_token,
                ApnsEnvironment::Sandbox,
                None,
                Some("Good"),
            )
            .unwrap();
        store
            .upsert_apns_device(
                &user.id,
                dead_token,
                ApnsEnvironment::Sandbox,
                None,
                Some("Dead"),
            )
            .unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let mut seen_paths = Vec::new();
            for _ in 0..2 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("").to_string();
                let lower = req.to_ascii_lowercase();
                assert!(lower.contains("authorization: bearer "));
                assert!(lower.contains("apns-topic: com.raphaelgc.zhermex"));
                assert!(lower.contains("apns-push-type: alert"));
                seen_paths.push(first_line.clone());

                let response = if first_line.contains(dead_token) {
                    "HTTP/1.1 410 Gone\r\nContent-Type: application/json\r\nContent-Length: 25\r\nConnection: close\r\n\r\n{\"reason\":\"Unregistered\"}"
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                };
                sock.write_all(response.as_bytes()).await.unwrap();
            }
            seen_paths
        });

        let cfg = ApnsConfig {
            team_id: "KC74NH6SS8".to_string(),
            key_id: "KEY1234567".to_string(),
            bundle_id: "com.raphaelgc.zhermex".to_string(),
            private_key: pem,
            sandbox: Some(true),
        };
        let resolved = ResolvedApnsConfig::resolve(&cfg).unwrap();
        let devices = store.list_apns_devices_for_user(&user.id).unwrap();
        let msg = Notification {
            title: "Hello".to_string(),
            body: "World".to_string(),
            url: Some("zhermex://session/s1?profile=default".to_string()),
            group: Some("Zhermex".to_string()),
        };

        let status = send_alert_to_devices(
            &resolved,
            &store,
            &devices,
            &msg,
            Some(&format!("http://{addr}")),
        )
        .await
        .unwrap();
        assert_eq!(status, 200);

        let paths = server.await.unwrap();
        assert_eq!(paths.len(), 2);

        // Dead device must have been automatically removed; good device remains.
        let remaining = store.list_apns_devices_for_user(&user.id).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].device_token, good_token);
    }

    #[test]
    fn live_activity_payloads_encode_events_attributes_and_dismissal_date() {
        assert_eq!(
            live_activity_topic("com.raphaelgc.zhermex"),
            "com.raphaelgc.zhermex.push-type.liveactivity"
        );
        assert!(normalize_live_activity_token(" not-hex ").is_err());
        assert_eq!(
            normalize_live_activity_token("ABCDEF0123456789ABCDEF0123456789").unwrap(),
            "abcdef0123456789abcdef0123456789"
        );

        let attributes = RunActivityAttributes {
            session_id: "sess_1".to_string(),
            profile_slug: "default".to_string(),
            run_id: "run_1".to_string(),
            avatar: None,
            started_at: 1_700_000_000.0,
        };
        let thinking = RunActivityContentState {
            phase: LiveActivityPhase::Thinking,
            session_title: "New chat".to_string(),
            active_tool: None,
            step_count: 0,
            completed_at: None,
            final_state: None,
        };

        let start = build_live_activity_payload(
            LiveActivityPushEvent::Start,
            Some(&attributes),
            &thinking,
            1_700_000_001,
            None,
            None,
        );
        assert_eq!(start["aps"]["event"], "start");
        assert_eq!(start["aps"]["attributes-type"], "RunActivityAttributes");
        assert_eq!(start["aps"]["attributes"]["sessionId"], "sess_1");
        assert_eq!(start["aps"]["attributes"]["runId"], "run_1");
        assert_eq!(start["aps"]["attributes"]["startedAt"], 1_700_000_000.0);
        assert_eq!(start["aps"]["content-state"]["phase"], "thinking");
        assert_eq!(start["aps"]["content-state"]["sessionTitle"], "New chat");
        assert!(start["aps"].get("session_title").is_none());

        let tool = RunActivityContentState {
            phase: LiveActivityPhase::Tool,
            session_title: "Build report".to_string(),
            active_tool: Some("write_file".to_string()),
            step_count: 2,
            completed_at: None,
            final_state: None,
        };
        let update = build_live_activity_payload(
            LiveActivityPushEvent::Update,
            Some(&attributes),
            &tool,
            1_700_000_002,
            None,
            None,
        );
        assert_eq!(update["aps"]["event"], "update");
        assert_eq!(update["aps"]["content-state"]["activeTool"], "write_file");
        assert_eq!(
            update["aps"]["content-state"]["sessionTitle"],
            "Build report"
        );
        assert_eq!(update["aps"]["content-state"]["stepCount"], 2);
        assert!(update["aps"].get("attributes").is_none());
        assert!(update["aps"].get("dismissal-date").is_none());
        assert!(update["aps"].get("alert").is_none());

        let completed = RunActivityContentState {
            phase: LiveActivityPhase::Completed,
            session_title: "Build report".to_string(),
            active_tool: None,
            step_count: 2,
            completed_at: Some(1_700_000_003.0),
            final_state: Some("Completed".to_string()),
        };
        let alert = LiveActivityAlert {
            title: "Zhermex finished: Build report".to_string(),
            body: "Completed in 42s".to_string(),
        };
        let alerting_update = build_live_activity_payload(
            LiveActivityPushEvent::Update,
            None,
            &completed,
            1_700_000_003,
            None,
            Some(&alert),
        );
        assert_eq!(alerting_update["aps"]["event"], "update");
        assert_eq!(
            alerting_update["aps"]["alert"]["title"],
            "Zhermex finished: Build report"
        );
        assert_eq!(alerting_update["aps"]["sound"], "default");
        assert_eq!(
            alerting_update["aps"]["content-state"]["phase"],
            "completed"
        );

        let end = build_live_activity_payload(
            LiveActivityPushEvent::End,
            Some(&attributes),
            &completed,
            1_700_000_003,
            Some(1_700_000_303),
            Some(&alert),
        );
        assert_eq!(end["aps"]["event"], "end");
        assert_eq!(end["aps"]["dismissal-date"], 1_700_000_303);
        assert_eq!(end["aps"]["content-state"]["phase"], "completed");
        assert_eq!(end["aps"]["content-state"]["finalState"], "Completed");
        assert!(end["aps"].get("alert").is_none());
    }

    #[tokio::test]
    async fn send_live_activity_push_uses_liveactivity_type_and_topic() {
        let (pem, _) = generate_test_p8_pem();
        let resolver = ResolvedApnsConfig::resolve(&ApnsConfig {
            team_id: "KC74NH6SS8".to_string(),
            key_id: "KEY1234567".to_string(),
            bundle_id: "com.raphaelgc.zhermex".to_string(),
            private_key: pem,
            sandbox: Some(true),
        })
        .unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = sock.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            req
        });

        let token = "0123456789abcdef0123456789abcdef";
        let state = RunActivityContentState {
            phase: LiveActivityPhase::Streaming,
            session_title: "Streaming".to_string(),
            active_tool: None,
            step_count: 1,
            completed_at: None,
            final_state: None,
        };
        let payload = build_live_activity_payload(
            LiveActivityPushEvent::Update,
            None,
            &state,
            1_700_000_010,
            None,
            None,
        );
        let outcome =
            send_live_activity_push(&resolver, &format!("http://{addr}"), token, &payload)
                .await
                .unwrap();
        assert_eq!(outcome, ApnsSendOutcome::Sent);

        let req = server.await.unwrap();
        let lower = req.to_ascii_lowercase();
        assert!(req.starts_with(&format!("POST /3/device/{token} HTTP/1.1")));
        assert!(lower.contains("apns-push-type: liveactivity"));
        assert!(lower.contains("apns-topic: com.raphaelgc.zhermex.push-type.liveactivity"));
        assert!(lower.contains("apns-priority: 10"));
        assert!(req.contains("\"event\":\"update\""));
        assert!(req.contains("\"phase\":\"streaming\""));
    }
}
