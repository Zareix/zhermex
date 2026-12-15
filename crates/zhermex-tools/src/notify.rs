use std::sync::Arc;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::RwLock;
use zhermex_core::config::{
    ApnsConfig, GlobalConfig, NotifierConfig, NotifierKind, interpolate_env,
};
use zhermex_core::traits::{Notification, Notifier, Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::GlobalStore;

const WEBHOOK_TIMEOUT_SECS: u64 = 15;

/// Shared pooled HTTP client; the timeout is applied per request.
static HTTP_CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .build()
        .expect("failed to build shared notifier HTTP client")
});

/// Generic HTTP Webhook notifier — works out of the box with Bark, ntfy, Pushover, Discord, etc.
#[derive(Debug, Clone)]
pub struct WebhookNotifier {
    config: NotifierConfig,
}

impl WebhookNotifier {
    pub fn from_config(config: NotifierConfig) -> Self {
        Self { config }
    }

    /// Sends the notification and returns the HTTP status code on success.
    /// Errors never carry the webhook URL (`without_url`) so secrets in the
    /// configured URL cannot leak into logs.
    pub async fn send_checked(&self, msg: Notification) -> Result<u16> {
        let resolved_url = interpolate_env(&self.config.url);
        if resolved_url.trim().is_empty() {
            return Err(ZhermexError::Config(
                "notifier URL is empty (check env var interpolation)".to_string(),
            ));
        }

        let method = Method::from_bytes(self.config.method.trim().to_uppercase().as_bytes())
            .map_err(|e| ZhermexError::Config(format!("invalid webhook HTTP method: {e}")))?;

        let mut headers = HeaderMap::new();
        for (k, v) in &self.config.headers {
            let resolved_v = interpolate_env(v);
            if resolved_v.is_empty() {
                continue;
            }
            let name = HeaderName::from_bytes(k.as_bytes())
                .map_err(|e| ZhermexError::Config(format!("invalid header name '{k}': {e}")))?;
            let val = HeaderValue::from_str(&resolved_v)
                .map_err(|e| ZhermexError::Config(format!("invalid header value '{k}': {e}")))?;
            headers.insert(name, val);
        }

        let body_str = if let Some(ref tmpl) = self.config.body_template {
            render_template(tmpl, &msg)
        } else {
            // Default Bark-compatible JSON payload
            let group = msg
                .group
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Zhermex");
            let mut payload = json!({
                "title": msg.title,
                "body": msg.body,
                "group": group,
            });
            if let Some(url) = msg.url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                payload["url"] = json!(url);
            }
            serde_json::to_string(&payload).unwrap_or_default()
        };

        if !headers.contains_key(CONTENT_TYPE) {
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        }

        let mut req = HTTP_CLIENT
            .request(method.clone(), &resolved_url)
            .timeout(Duration::from_secs(WEBHOOK_TIMEOUT_SECS))
            .headers(headers);
        if method != Method::GET {
            req = req.body(body_str);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| ZhermexError::Tool(format!("webhook send failed: {}", e.without_url())))?;
        let status = resp.status();
        if !status.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            return Err(ZhermexError::Tool(format!(
                "webhook returned HTTP {}: {}",
                status.as_u16(),
                err_body.chars().take(300).collect::<String>()
            )));
        }

        Ok(status.as_u16())
    }
}

/// Target context needed by user-scoped notifiers such as APNs.
pub struct NotifyTarget<'a> {
    pub global_store: &'a GlobalStore,
    pub user_id: Option<&'a str>,
    pub profile_slug: &'a str,
}

/// Native iOS APNs notifier targeting all registered devices of a user.
#[derive(Clone)]
pub struct ApnsNotifier {
    config: ApnsConfig,
    global_store: GlobalStore,
    user_id: String,
}

impl ApnsNotifier {
    pub fn new(config: ApnsConfig, global_store: GlobalStore, user_id: String) -> Self {
        Self {
            config,
            global_store,
            user_id,
        }
    }
}

#[async_trait]
impl Notifier for ApnsNotifier {
    async fn send(&self, msg: Notification) -> Result<()> {
        crate::apns::send_alert_to_user(&self.config, &self.global_store, &self.user_id, &msg)
            .await
            .map(|_| ())
    }
}

pub fn build_notifier(
    cfg: &NotifierConfig,
    global_store: Option<GlobalStore>,
    user_id: Option<String>,
) -> Result<Arc<dyn Notifier>> {
    match cfg.kind {
        NotifierKind::Webhook => Ok(Arc::new(WebhookNotifier::from_config(cfg.clone()))),
        NotifierKind::Apns => {
            let apns_cfg = cfg.apns.clone().ok_or_else(|| {
                ZhermexError::Config("APNs notifier is missing its 'apns' section".to_string())
            })?;
            let store = global_store.ok_or_else(|| {
                ZhermexError::Tool("APNs notifier requires GlobalStore".to_string())
            })?;
            let uid = user_id.filter(|u| !u.trim().is_empty()).ok_or_else(|| {
                ZhermexError::Tool("APNs notifier requires a target user_id".to_string())
            })?;
            Ok(Arc::new(ApnsNotifier::new(apns_cfg, store, uid)))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum BlockTag {
    If { var: String, negated: bool },
    Else,
    EndIf,
}

#[derive(Debug, Clone)]
enum TemplateToken<'a> {
    Text(String),
    Tag { kind: BlockTag, raw: &'a str },
}

fn parse_block_tag(raw_inner: &str) -> Option<(BlockTag, bool, bool)> {
    let (inner, trim_before) = match raw_inner.strip_prefix('-') {
        Some(rest) => (rest, true),
        None => (raw_inner, false),
    };
    let (inner, trim_after) = match inner.strip_suffix('-') {
        Some(rest) => (rest, true),
        None => (inner, false),
    };
    let trimmed = inner.trim();
    if trimmed == "endif" {
        return Some((BlockTag::EndIf, trim_before, trim_after));
    }
    if trimmed == "else" {
        return Some((BlockTag::Else, trim_before, trim_after));
    }
    let rest = trimmed
        .strip_prefix("if")
        .filter(|r| r.starts_with(char::is_whitespace))?
        .trim();
    let (negated, var) = if let Some(after_not) = rest
        .strip_prefix("not")
        .filter(|r| r.starts_with(char::is_whitespace))
    {
        (true, after_not.trim())
    } else if let Some(after_bang) = rest.strip_prefix('!') {
        (true, after_bang.trim())
    } else {
        (false, rest)
    };
    if var.is_empty() || !var.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    Some((
        BlockTag::If {
            var: var.to_string(),
            negated,
        },
        trim_before,
        trim_after,
    ))
}

fn tokenize_blocks(template: &str) -> Vec<TemplateToken<'_>> {
    let mut tokens = Vec::new();
    let mut rest = template;
    let mut trim_next_leading = false;

    let push_text = |tokens: &mut Vec<TemplateToken<'_>>, s: &str, trim_leading: bool| {
        let slice = if trim_leading { s.trim_start() } else { s };
        if !slice.is_empty() {
            tokens.push(TemplateToken::Text(slice.to_string()));
        }
    };

    while let Some(open) = rest.find("{%") {
        let after_open = &rest[open + 2..];
        let Some(close) = after_open.find("%}") else {
            break;
        };
        let raw_inner = &after_open[..close];
        let raw_tag = &rest[open..open + 2 + close + 2];
        let before = &rest[..open];

        if let Some((kind, trim_before, trim_after)) = parse_block_tag(raw_inner) {
            let before_slice = if trim_next_leading {
                before.trim_start()
            } else {
                before
            };
            let before_slice = if trim_before {
                before_slice.trim_end()
            } else {
                before_slice
            };
            if !before_slice.is_empty() {
                tokens.push(TemplateToken::Text(before_slice.to_string()));
            } else if trim_before
                && before.is_empty()
                && let Some(TemplateToken::Text(prev)) = tokens.last_mut()
            {
                let trimmed_len = prev.trim_end().len();
                prev.truncate(trimmed_len);
            }
            tokens.push(TemplateToken::Tag { kind, raw: raw_tag });
            trim_next_leading = trim_after;
        } else {
            push_text(&mut tokens, before, trim_next_leading);
            tokens.push(TemplateToken::Text(raw_tag.to_string()));
            trim_next_leading = false;
        }

        rest = &after_open[close + 2..];
    }

    if !rest.is_empty() {
        push_text(&mut tokens, rest, trim_next_leading);
    }

    tokens
}

fn is_var_truthy(var: &str, msg: &Notification) -> bool {
    match var {
        "url" => msg
            .url
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty()),
        "group" => msg
            .group
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty()),
        "title" => !msg.title.trim().is_empty(),
        "body" => !msg.body.trim().is_empty(),
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockStop {
    Eof,
    Else,
    EndIf,
}

fn eval_tokens(
    tokens: &[TemplateToken<'_>],
    idx: &mut usize,
    msg: &Notification,
    stop_on_else: bool,
    stop_on_endif: bool,
) -> (String, BlockStop) {
    let mut out = String::new();
    while *idx < tokens.len() {
        match &tokens[*idx] {
            TemplateToken::Text(t) => {
                out.push_str(t);
                *idx += 1;
            }
            TemplateToken::Tag {
                kind: BlockTag::Else,
                raw,
            } => {
                if stop_on_else {
                    *idx += 1;
                    return (out, BlockStop::Else);
                }
                out.push_str(raw);
                *idx += 1;
            }
            TemplateToken::Tag {
                kind: BlockTag::EndIf,
                raw,
            } => {
                if stop_on_endif {
                    *idx += 1;
                    return (out, BlockStop::EndIf);
                }
                out.push_str(raw);
                *idx += 1;
            }
            TemplateToken::Tag {
                kind: BlockTag::If { var, negated },
                raw,
            } => {
                let cond = is_var_truthy(var, msg) ^ *negated;
                let open_raw = *raw;
                *idx += 1;

                let (then_text, stop) = eval_tokens(tokens, idx, msg, true, true);
                match stop {
                    BlockStop::EndIf => {
                        if cond {
                            out.push_str(&then_text);
                        }
                    }
                    BlockStop::Else => {
                        let (else_text, else_stop) = eval_tokens(tokens, idx, msg, false, true);
                        if else_stop == BlockStop::EndIf {
                            if cond {
                                out.push_str(&then_text);
                            } else {
                                out.push_str(&else_text);
                            }
                        } else {
                            // Unclosed {% if %} ... {% else %} — preserve literal output safely.
                            out.push_str(open_raw);
                            out.push_str(&then_text);
                            out.push_str("{% else %}");
                            out.push_str(&else_text);
                        }
                    }
                    BlockStop::Eof => {
                        // Unclosed {% if %} — preserve literal output safely.
                        out.push_str(open_raw);
                        out.push_str(&then_text);
                    }
                }
            }
        }
    }
    (out, BlockStop::Eof)
}

fn substitute_placeholders(input: &str, msg: &Notification) -> String {
    let title_json = serde_json::to_string(&msg.title).unwrap_or_else(|_| "\"\"".to_string());
    let body_json = serde_json::to_string(&msg.body).unwrap_or_else(|_| "\"\"".to_string());
    let group_raw = msg
        .group
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Zhermex");
    let group_json = serde_json::to_string(group_raw).unwrap_or_else(|_| "\"Zhermex\"".to_string());
    let url_raw = msg
        .url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("");
    let url_json = serde_json::to_string(url_raw).unwrap_or_else(|_| "\"\"".to_string());

    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 2..];
        let Some(close) = after_open.find("}}") else {
            out.push_str(&rest[open..]);
            return out;
        };
        let inner = &after_open[..close];
        if let Some(nested) = inner.find("{{") {
            out.push_str(&rest[open..open + 2 + nested]);
            rest = &after_open[nested..];
            continue;
        }

        let trimmed = inner.trim();
        let (var, filter) = match trimmed.split_once('|') {
            Some((v, f)) => (v.trim(), Some(f.trim())),
            None => (trimmed, None),
        };
        let replacement = match (var, filter) {
            ("title", Some("json")) => Some(title_json.as_str()),
            ("body", Some("json")) => Some(body_json.as_str()),
            ("group", Some("json")) => Some(group_json.as_str()),
            ("url", Some("json")) => Some(url_json.as_str()),
            ("title", None) => Some(msg.title.as_str()),
            ("body", None) => Some(msg.body.as_str()),
            ("group", None) => Some(group_raw),
            ("url", None) => Some(url_raw),
            _ => None,
        };
        if let Some(val) = replacement {
            out.push_str(val);
        } else {
            out.push_str(&rest[open..open + 2 + close + 2]);
        }
        rest = &after_open[close + 2..];
    }
    out.push_str(rest);
    out
}

pub fn render_template(template: &str, msg: &Notification) -> String {
    let tokens = tokenize_blocks(template);
    let mut idx = 0;
    let (evaluated, _) = eval_tokens(&tokens, &mut idx, msg, false, false);
    substitute_placeholders(&evaluated, msg)
}

pub fn notifier_kind_str(kind: NotifierKind) -> &'static str {
    match kind {
        NotifierKind::Webhook => "webhook",
        NotifierKind::Apns => "apns",
    }
}

/// Sends via the configured notifier and returns `(kind, http_status)`.
pub async fn send_notification_checked(
    cfg: &NotifierConfig,
    msg: Notification,
    target: Option<&NotifyTarget<'_>>,
) -> Result<(&'static str, u16)> {
    match cfg.kind {
        NotifierKind::Webhook => {
            let notifier = WebhookNotifier::from_config(cfg.clone());
            let status = notifier.send_checked(msg).await?;
            Ok(("webhook", status))
        }
        NotifierKind::Apns => {
            let apns_cfg = cfg.apns.as_ref().ok_or_else(|| {
                ZhermexError::Config(
                    "APNs notifier is missing its 'apns' configuration".to_string(),
                )
            })?;
            let target = target.ok_or_else(|| {
                ZhermexError::Tool("APNs notifier requires a user/store target".to_string())
            })?;
            let resolved_user_id = match target.user_id.map(str::trim).filter(|s| !s.is_empty()) {
                Some(uid) => uid.to_string(),
                None => target
                    .global_store
                    .get_profile_by_slug(target.profile_slug)?
                    .map(|p| p.owner_user_id)
                    .ok_or_else(|| {
                        ZhermexError::NotFound(format!(
                            "cannot resolve owner user for profile '{}'",
                            target.profile_slug
                        ))
                    })?,
            };
            let status = crate::apns::send_alert_to_user(
                apns_cfg,
                target.global_store,
                &resolved_user_id,
                &msg,
            )
            .await?;
            Ok(("apns", status))
        }
    }
}

#[async_trait]
impl Notifier for WebhookNotifier {
    async fn send(&self, msg: Notification) -> Result<()> {
        self.send_checked(msg).await.map(|_| ())
    }
}

pub struct NotifyTool {
    global_cfg: Arc<RwLock<GlobalConfig>>,
    default_notifier: Option<String>,
    global_store: Option<GlobalStore>,
    secret_provider: Option<Arc<dyn zhermex_core::secrets::SecretProvider>>,
}

impl NotifyTool {
    pub fn new(
        global_cfg: Arc<RwLock<GlobalConfig>>,
        default_notifier: Option<String>,
        global_store: Option<GlobalStore>,
    ) -> Self {
        Self {
            global_cfg,
            default_notifier,
            global_store,
            secret_provider: None,
        }
    }

    pub fn with_secret_provider(
        mut self,
        provider: Option<Arc<dyn zhermex_core::secrets::SecretProvider>>,
    ) -> Self {
        self.secret_provider = provider;
        self
    }
}

#[derive(Deserialize)]
struct NotifyArgs {
    title: String,
    body: String,
    url: Option<String>,
    group: Option<String>,
    notifier: Option<String>,
}

#[async_trait]
impl Tool for NotifyTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "notify".to_string(),
            description: "Send a push notification to the user via a configured notifier (iOS APNs or webhook such as Bark).".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Notification title" },
                    "body": { "type": "string", "description": "Notification body text" },
                    "url": { "type": "string", "description": "Optional URL opened when tapping the notification" },
                    "group": { "type": "string", "description": "Optional notification group (default 'Zhermex')" },
                    "notifier": { "type": "string", "description": "Optional notifier name from config.yaml (defaults to profile default_notifier)" }
                },
                "required": ["title", "body"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: NotifyArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid notify args: {e}")))?;

        let notifier_name = parsed.notifier.or_else(|| self.default_notifier.clone());

        let (notifier_label, notifier_cfg) = {
            let global = self.global_cfg.read().await;
            match notifier_name.as_deref() {
                Some(name) => (name.to_string(), global.notifiers.get(name).cloned()),
                None => global
                    .notifiers
                    .iter()
                    .next()
                    .map(|(k, v)| (k.clone(), Some(v.clone())))
                    .unwrap_or_else(|| (String::from("-"), None)),
            }
        };

        let Some(raw_cfg) = notifier_cfg else {
            return Ok(ToolOutput {
                content:
                    "No notifier configured in config.yaml (add an APNs or webhook notifier under `notifiers:`)."
                        .to_string(),
                is_error: true,
            });
        };
        let cfg = crate::secrets::resolve_notifier_config_secrets(
            self.secret_provider.as_deref(),
            &raw_cfg,
        )
        .await;

        let msg = Notification {
            title: parsed.title,
            body: parsed.body,
            url: parsed
                .url
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            group: parsed
                .group
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
        };

        // Never log title/body/url/headers — only routing metadata and status.
        let req_id = ctx.request_id.as_deref().unwrap_or("-");
        let run_id = ctx.run_id.as_deref().unwrap_or("-");
        let session_id = ctx.session_id.as_deref().unwrap_or("-");
        let user_id = ctx.user_id.as_deref().unwrap_or("-");
        let target = self.global_store.as_ref().map(|store| NotifyTarget {
            global_store: store,
            user_id: ctx.user_id.as_deref(),
            profile_slug: &ctx.profile_slug,
        });
        let expected_kind = notifier_kind_str(cfg.kind);
        let started = Instant::now();
        match send_notification_checked(&cfg, msg, target.as_ref()).await {
            Ok((notifier_kind, status)) => {
                tracing::info!(
                    event = "notification.sent",
                    request_id = %req_id,
                    run_id = %run_id,
                    session_id = %session_id,
                    profile = %ctx.profile_slug,
                    user_id = %user_id,
                    source = "chat",
                    notifier = %notifier_label,
                    notifier_kind,
                    trigger = "tool",
                    status,
                    duration_ms = started.elapsed().as_millis() as u64,
                    "notification.sent"
                );
                Ok(ToolOutput {
                    content: "Notification sent.".to_string(),
                    is_error: false,
                })
            }
            Err(ref e) => {
                tracing::warn!(
                    event = "notification.failed",
                    request_id = %req_id,
                    run_id = %run_id,
                    session_id = %session_id,
                    profile = %ctx.profile_slug,
                    user_id = %user_id,
                    source = "chat",
                    notifier = %notifier_label,
                    notifier_kind = expected_kind,
                    trigger = "tool",
                    status = 0u16,
                    error_class = e.error_class(),
                    duration_ms = started.elapsed().as_millis() as u64,
                    error = %e,
                    "notification.failed"
                );
                Ok(ToolOutput {
                    content: format!("Failed to send notification: {e}"),
                    is_error: true,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_bark_json_template_safely() {
        let tmpl =
            r#"{"title": {{title | json}}, "body": {{body | json}}, "group": {{group | json}}}"#;
        let rendered = render_template(
            tmpl,
            &Notification {
                title: "Build \"OK\"".to_string(),
                body: "Line 1\nLine 2".to_string(),
                url: None,
                group: Some("Zhermex".to_string()),
            },
        );
        let parsed: Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(parsed["title"], "Build \"OK\"");
        assert_eq!(parsed["body"], "Line 1\nLine 2");
        assert_eq!(parsed["group"], "Zhermex");
    }

    #[test]
    fn conditional_url_block_omits_field_when_absent_or_blank() {
        let tmpl = r#"{
  "title": {{title | json}},
  "body": {{body | json}},
  "group": {{group | json}}{% if url %},
  "url": {{url | json}}{% endif %}
}"#;

        for missing_url in [None, Some(String::new()), Some("   ".to_string())] {
            let rendered = render_template(
                tmpl,
                &Notification {
                    title: "Alert".to_string(),
                    body: "No link".to_string(),
                    url: missing_url,
                    group: Some("Deals".to_string()),
                },
            );
            let parsed: Value = serde_json::from_str(&rendered).unwrap();
            assert_eq!(parsed["title"], "Alert");
            assert_eq!(parsed["body"], "No link");
            assert_eq!(parsed["group"], "Deals");
            assert!(
                parsed.get("url").is_none(),
                "url key should be omitted: {rendered}"
            );
        }

        let rendered_with_url = render_template(
            tmpl,
            &Notification {
                title: "Alert".to_string(),
                body: "With link".to_string(),
                url: Some("https://example.com/deal".to_string()),
                group: None,
            },
        );
        let parsed: Value = serde_json::from_str(&rendered_with_url).unwrap();
        assert_eq!(parsed["url"], "https://example.com/deal");
        assert_eq!(parsed["group"], "Zhermex");
    }

    #[test]
    fn conditional_else_negation_and_trim_tags_work() {
        let tmpl = r#"{
  "title": {{ title | json }}
  {%- if url %},
  "click": {{ url | json }}
  {%- else %},
  "fallback": true
  {%- endif %}
}"#;

        let without_url: Value = serde_json::from_str(&render_template(
            tmpl,
            &Notification {
                title: "Hi".to_string(),
                body: "Body".to_string(),
                url: None,
                group: None,
            },
        ))
        .unwrap();
        assert!(without_url.get("click").is_none());
        assert_eq!(without_url["fallback"], true);

        let with_url: Value = serde_json::from_str(&render_template(
            tmpl,
            &Notification {
                title: "Hi".to_string(),
                body: "Body".to_string(),
                url: Some("https://example.com".to_string()),
                group: None,
            },
        ))
        .unwrap();
        assert_eq!(with_url["click"], "https://example.com");
        assert!(with_url.get("fallback").is_none());

        let negated = render_template(
            "{% if not url %}no-url{% endif %}{% if group %}:{{group}}{% endif %}",
            &Notification {
                title: "t".to_string(),
                body: "b".to_string(),
                url: None,
                group: Some("Ops".to_string()),
            },
        );
        assert_eq!(negated, "no-url:Ops");
    }

    #[test]
    fn substituted_values_are_not_re_interpreted_as_template_syntax() {
        let tmpl = r#"{"title": {{title | json}}, "body": {{body | json}}}"#;
        let rendered = render_template(
            tmpl,
            &Notification {
                title: "{{body}} {% if url %}injected{% endif %}".to_string(),
                body: "secret".to_string(),
                url: Some("https://example.com".to_string()),
                group: None,
            },
        );
        let parsed: Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(parsed["title"], "{{body}} {% if url %}injected{% endif %}");
        assert_eq!(parsed["body"], "secret");
    }
}
