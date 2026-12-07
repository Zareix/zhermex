use std::sync::Arc;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::RwLock;
use zhermex_core::config::{GlobalConfig, NotifierConfig, NotifierKind, interpolate_env};
use zhermex_core::traits::{Notification, Notifier, Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};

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
            let mut payload = json!({
                "title": msg.title,
                "body": msg.body,
                "group": msg.group.as_deref().unwrap_or("Zhermex"),
            });
            if let Some(ref url) = msg.url {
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

pub fn build_notifier(cfg: &NotifierConfig) -> Result<Arc<dyn Notifier>> {
    match cfg.kind {
        NotifierKind::Webhook => Ok(Arc::new(WebhookNotifier::from_config(cfg.clone()))),
    }
}

pub fn render_template(template: &str, msg: &Notification) -> String {
    let title_json = serde_json::to_string(&msg.title).unwrap_or_else(|_| "\"\"".to_string());
    let body_json = serde_json::to_string(&msg.body).unwrap_or_else(|_| "\"\"".to_string());
    let group_raw = msg.group.as_deref().unwrap_or("Zhermex");
    let group_json = serde_json::to_string(group_raw).unwrap_or_else(|_| "\"Zhermex\"".to_string());
    let url_raw = msg.url.as_deref().unwrap_or("");
    let url_json = serde_json::to_string(url_raw).unwrap_or_else(|_| "\"\"".to_string());

    template
        .replace("{{title | json}}", &title_json)
        .replace("{{body | json}}", &body_json)
        .replace("{{group | json}}", &group_json)
        .replace("{{url | json}}", &url_json)
        .replace("{{title}}", &msg.title)
        .replace("{{body}}", &msg.body)
        .replace("{{group}}", group_raw)
        .replace("{{url}}", url_raw)
}

/// Sends via the configured notifier and returns `(kind, http_status)`.
pub async fn send_notification_checked(
    cfg: &NotifierConfig,
    msg: Notification,
) -> Result<(&'static str, u16)> {
    match cfg.kind {
        NotifierKind::Webhook => {
            let notifier = WebhookNotifier::from_config(cfg.clone());
            let status = notifier.send_checked(msg).await?;
            Ok(("webhook", status))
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
}

impl NotifyTool {
    pub fn new(global_cfg: Arc<RwLock<GlobalConfig>>, default_notifier: Option<String>) -> Self {
        Self {
            global_cfg,
            default_notifier,
        }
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
            description: "Send a push notification to the user via a configured webhook notifier (e.g. Bark).".to_string(),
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

        let Some(cfg) = notifier_cfg else {
            return Ok(ToolOutput {
                content:
                    "No notifier configured in config.yaml (add a Bark webhook under `notifiers:`)."
                        .to_string(),
                is_error: true,
            });
        };

        let msg = Notification {
            title: parsed.title,
            body: parsed.body,
            url: parsed.url,
            group: parsed.group,
        };

        // Never log title/body/url/headers — only routing metadata and status.
        let req_id = ctx.request_id.as_deref().unwrap_or("-");
        let run_id = ctx.run_id.as_deref().unwrap_or("-");
        let session_id = ctx.session_id.as_deref().unwrap_or("-");
        let user_id = ctx.user_id.as_deref().unwrap_or("-");
        let started = Instant::now();
        match send_notification_checked(&cfg, msg).await {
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
                    notifier_kind = "webhook",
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
}
