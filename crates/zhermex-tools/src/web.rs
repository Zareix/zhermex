use std::collections::BTreeMap;
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;
use zhermex_core::config::{WebFetchProviderKind, WebFetchToolConfig, interpolate_env};
use zhermex_core::traits::{
    Tool, ToolContext, ToolDefinition, ToolOutput, WebFetchProvider, WebFetchRequest,
    WebFetchResult,
};
use zhermex_core::{Result, ZhermexError};

const DEFAULT_MAX_CHARS: usize = 30_000;
const MAX_ALLOWED_CHARS: usize = 100_000;
const MAX_DOWNLOAD_BYTES: usize = 2 * 1024 * 1024;
const BUILTIN_FETCH_TIMEOUT_SECS: u64 = 20;
const DONSETCH_TIMEOUT_SECS: u64 = 90;

/// Built-in lightweight Rust HTTP GET + HTML-to-Markdown provider.
pub struct BuiltinWebFetchProvider;

#[async_trait]
impl WebFetchProvider for BuiltinWebFetchProvider {
    fn name(&self) -> &'static str {
        "builtin"
    }

    async fn fetch(
        &self,
        req: WebFetchRequest,
        cancel: CancellationToken,
    ) -> Result<WebFetchResult> {
        let url = req.url.trim();
        let max_chars = req
            .max_chars
            .unwrap_or(DEFAULT_MAX_CHARS)
            .clamp(500, MAX_ALLOWED_CHARS);

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(BUILTIN_FETCH_TIMEOUT_SECS))
            .redirect(reqwest::redirect::Policy::limited(5))
            .user_agent("Zhermex/0.1 (+https://github.com/Zareix/zhermex)")
            .build()
            .map_err(|e| ZhermexError::Tool(format!("failed to build HTTP client: {e}")))?;

        let req_fut = client
            .get(url)
            .header(
                reqwest::header::ACCEPT,
                "text/markdown, text/html;q=0.9, application/json;q=0.8, text/plain;q=0.7, */*;q=0.5",
            )
            .send();

        let resp = tokio::select! {
            _ = cancel.cancelled() => {
                return Ok(WebFetchResult {
                    content: "web_fetch cancelled".to_string(),
                    is_error: true,
                });
            }
            res = req_fut => match res {
                Ok(r) => r,
                Err(e) => {
                    return Ok(WebFetchResult {
                        content: format!("HTTP request failed: {e}"),
                        is_error: true,
                    });
                }
            }
        };

        let status = resp.status();
        let final_url = resp.url().to_string();
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_lowercase();

        let mut bytes = Vec::new();
        let mut download_truncated = false;
        let mut stream = resp.bytes_stream();
        while let Some(chunk_res) = tokio::select! {
            _ = cancel.cancelled() => {
                return Ok(WebFetchResult {
                    content: "web_fetch cancelled".to_string(),
                    is_error: true,
                });
            }
            item = stream.next() => item,
        } {
            match chunk_res {
                Ok(chunk) => {
                    if bytes.len() + chunk.len() > MAX_DOWNLOAD_BYTES {
                        let take = MAX_DOWNLOAD_BYTES.saturating_sub(bytes.len());
                        bytes.extend_from_slice(&chunk[..take]);
                        download_truncated = true;
                        break;
                    }
                    bytes.extend_from_slice(&chunk);
                }
                Err(e) => {
                    return Ok(WebFetchResult {
                        content: format!("Error reading response body: {e}"),
                        is_error: true,
                    });
                }
            }
        }

        let raw_text = String::from_utf8_lossy(&bytes).into_owned();
        let mut body = if req.raw {
            raw_text
        } else if content_type.contains("json") {
            serde_json::from_str::<Value>(&raw_text)
                .and_then(|v| serde_json::to_string_pretty(&v))
                .unwrap_or(raw_text)
        } else if content_type.contains("html") || looks_like_html(&raw_text) {
            html_to_readable_text(&raw_text)
        } else {
            raw_text
        };

        let mut char_truncated = false;
        if body.chars().count() > max_chars {
            body = body.chars().take(max_chars).collect();
            char_truncated = true;
        }

        let mut header = format!("URL: {final_url}\nStatus: {}", status.as_u16());
        if !content_type.is_empty() {
            header.push_str(&format!("\nContent-Type: {content_type}"));
        }
        if download_truncated || char_truncated {
            body.push_str(&format!(
                "\n\n[... content truncated at {max_chars} chars ...]"
            ));
        }

        Ok(WebFetchResult {
            content: format!("{header}\n\n{body}"),
            is_error: !status.is_success(),
        })
    }
}

/// DonSeTch CLI provider (`donsetch fetch <url> ...`).
pub struct DonsetchWebFetchProvider {
    command: String,
    extra_args: Vec<String>,
    env: BTreeMap<String, String>,
}

impl DonsetchWebFetchProvider {
    pub fn new(command: String, extra_args: Vec<String>, env: BTreeMap<String, String>) -> Self {
        let cmd = if command.trim().is_empty() {
            "donsetch".to_string()
        } else {
            command.trim().to_string()
        };
        Self {
            command: cmd,
            extra_args,
            env,
        }
    }

    pub fn build_cli_args(&self, req: &WebFetchRequest) -> Vec<String> {
        let mut args = vec!["fetch".to_string(), req.url.trim().to_string()];

        if let Some(focus) = req
            .focus
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            args.push("--focus".to_string());
            args.push(focus.to_string());
        }
        if req.toc {
            args.push("--toc".to_string());
        }
        if let Some(section) = req
            .section
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            args.push("--section".to_string());
            args.push(section.to_string());
        }
        for pattern in &req.must_contain {
            let trimmed = pattern.trim();
            if !trimmed.is_empty() {
                args.push("--must-contain".to_string());
                args.push(trimmed.to_string());
            }
        }
        if let Some(max_chars) = req.max_chars {
            args.push("--max-chars".to_string());
            args.push(max_chars.clamp(500, MAX_ALLOWED_CHARS).to_string());
        }
        if let Some(offset) = req.offset {
            args.push("--offset".to_string());
            args.push(offset.to_string());
        }
        if req.links {
            args.push("--links".to_string());
        }
        if let Some(transcript) = req
            .transcript
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if transcript.eq_ignore_ascii_case("true") {
                args.push("--transcript".to_string());
            } else if !transcript.eq_ignore_ascii_case("false") {
                args.push(format!("--transcript={transcript}"));
            }
        }
        if let Some(tier2) = req.tier2.as_deref().map(str::trim)
            && matches!(tier2, "auto" | "force" | "off")
        {
            args.push("--tier2".to_string());
            args.push(tier2.to_string());
        }

        for extra in &self.extra_args {
            let trimmed = extra.trim();
            if !trimmed.is_empty() {
                args.push(trimmed.to_string());
            }
        }

        args
    }
}

#[async_trait]
impl WebFetchProvider for DonsetchWebFetchProvider {
    fn name(&self) -> &'static str {
        "donsetch"
    }

    async fn fetch(
        &self,
        req: WebFetchRequest,
        cancel: CancellationToken,
    ) -> Result<WebFetchResult> {
        let cli_args = self.build_cli_args(&req);
        let resolved_cmd = interpolate_env(&self.command);

        let mut cmd = Command::new(&resolved_cmd);
        cmd.args(&cli_args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        for (k, v) in &self.env {
            cmd.env(k, interpolate_env(v));
        }

        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(WebFetchResult {
                    content: format!(
                        "DonSeTch binary '{resolved_cmd}' was not found in PATH. Install it (e.g. `npm install -g donsetch` or `brew tap dondai44423/donsetch && brew install donsetch`) or set `tools.web_fetch.donsetch_command` to the executable path in Settings."
                    ),
                    is_error: true,
                });
            }
            Err(e) => {
                return Ok(WebFetchResult {
                    content: format!("Failed to start donsetch command '{resolved_cmd}': {e}"),
                    is_error: true,
                });
            }
        };

        let output = tokio::select! {
            _ = cancel.cancelled() => {
                return Ok(WebFetchResult {
                    content: "web_fetch (donsetch) cancelled".to_string(),
                    is_error: true,
                });
            }
            res = tokio::time::timeout(Duration::from_secs(DONSETCH_TIMEOUT_SECS), child.wait_with_output()) => {
                match res {
                    Ok(Ok(out)) => out,
                    Ok(Err(e)) => {
                        return Ok(WebFetchResult {
                            content: format!("Error waiting for donsetch process: {e}"),
                            is_error: true,
                        });
                    }
                    Err(_) => {
                        return Ok(WebFetchResult {
                            content: format!("donsetch fetch timed out after {DONSETCH_TIMEOUT_SECS}s"),
                            is_error: true,
                        });
                    }
                }
            }
        };

        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

        if !output.status.success() {
            let code = output
                .status
                .code()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "signal".to_string());
            let mut msg = format!("donsetch fetch exited with code {code}");
            if !stderr.is_empty() {
                msg.push_str("\n\n");
                msg.push_str(&stderr);
            }
            if !stdout.is_empty() {
                msg.push_str("\n\n");
                msg.push_str(&stdout);
            }
            return Ok(WebFetchResult {
                content: msg,
                is_error: true,
            });
        }

        let content = if !stdout.is_empty() {
            stdout
        } else if !stderr.is_empty() {
            stderr
        } else {
            "(empty response from donsetch)".to_string()
        };

        Ok(WebFetchResult {
            content,
            is_error: false,
        })
    }
}

/// Agent `web_fetch` tool backed by the configured `WebFetchProvider`.
pub struct WebFetchTool {
    kind: WebFetchProviderKind,
    provider: Arc<dyn WebFetchProvider>,
}

impl WebFetchTool {
    pub fn from_config(cfg: &WebFetchToolConfig, env: BTreeMap<String, String>) -> Option<Self> {
        match cfg.provider {
            WebFetchProviderKind::None => None,
            WebFetchProviderKind::Builtin => Some(Self {
                kind: WebFetchProviderKind::Builtin,
                provider: Arc::new(BuiltinWebFetchProvider),
            }),
            WebFetchProviderKind::Donsetch => Some(Self {
                kind: WebFetchProviderKind::Donsetch,
                provider: Arc::new(DonsetchWebFetchProvider::new(
                    cfg.donsetch_command.clone(),
                    cfg.donsetch_args.clone(),
                    env,
                )),
            }),
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TranscriptArg {
    Bool(bool),
    Lang(String),
}

impl TranscriptArg {
    fn into_option(self) -> Option<String> {
        match self {
            Self::Bool(true) => Some("true".to_string()),
            Self::Bool(false) => None,
            Self::Lang(s) => {
                let trimmed = s.trim();
                if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("false") {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            }
        }
    }
}

#[derive(Deserialize)]
struct WebFetchArgs {
    url: String,
    #[serde(default)]
    max_chars: Option<usize>,
    #[serde(default)]
    raw: bool,
    #[serde(default)]
    focus: Option<String>,
    #[serde(default)]
    toc: bool,
    #[serde(default)]
    section: Option<String>,
    #[serde(default)]
    must_contain: Vec<String>,
    #[serde(default)]
    offset: Option<usize>,
    #[serde(default)]
    links: bool,
    #[serde(default)]
    transcript: Option<TranscriptArg>,
    #[serde(default)]
    tier2: Option<String>,
}

#[async_trait]
impl Tool for WebFetchTool {
    fn definition(&self) -> ToolDefinition {
        match self.kind {
            WebFetchProviderKind::Donsetch => ToolDefinition {
                name: "web_fetch".to_string(),
                description: "Fetch a web page, PDF, YouTube video, or structured site record via DonSeTch and return clean Markdown. Supports targeted extraction with `focus`, `toc`, `section`, `must_contain`, pagination (`offset`), and optional YouTube `transcript`.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "url": { "type": "string", "description": "Absolute http:// or https:// URL to fetch" },
                        "focus": { "type": "string", "description": "Extract only the passages most relevant to this query/topic (saves tokens; mutually exclusive with toc and must_contain)" },
                        "toc": { "type": "boolean", "description": "Return only the heading table of contents with sN section IDs" },
                        "section": { "type": "string", "description": "Read a specific section by sN ID or heading title" },
                        "must_contain": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Up to 8 phrases or /regex/ patterns to verify on the page"
                        },
                        "max_chars": { "type": "integer", "minimum": 500, "maximum": 100000, "description": "Maximum characters to return" },
                        "offset": { "type": "integer", "minimum": 0, "description": "Character offset to continue reading a paginated response" },
                        "links": { "type": "boolean", "description": "Keep full citation URLs in Markdown links" },
                        "transcript": {
                            "oneOf": [{ "type": "boolean" }, { "type": "string" }],
                            "description": "For YouTube videos: true for default captions or a BCP-47 language code (e.g. 'fr', 'en')"
                        },
                        "tier2": {
                            "type": "string",
                            "enum": ["auto", "force", "off"],
                            "description": "Browser fallback control: auto (default), force, or off"
                        }
                    },
                    "required": ["url"]
                }),
            },
            WebFetchProviderKind::Builtin | WebFetchProviderKind::None => ToolDefinition {
                name: "web_fetch".to_string(),
                description: "Fetch a web page or HTTP endpoint (GET) and extract readable text/markdown, JSON, or raw content. Use MCP browser tools (e.g. bladebro) if JS rendering or interaction is required.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "url": { "type": "string", "description": "Absolute http:// or https:// URL to fetch" },
                        "max_chars": { "type": "integer", "minimum": 500, "maximum": 100000, "description": "Maximum characters to return (default 30000)" },
                        "raw": { "type": "boolean", "description": "If true, return raw response text without HTML-to-text extraction" }
                    },
                    "required": ["url"]
                }),
            },
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: WebFetchArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid web_fetch arguments: {e}")))?;

        let url = parsed.url.trim();
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Ok(ToolOutput {
                content: "web_fetch requires an http:// or https:// URL".to_string(),
                is_error: true,
            });
        }

        let req = WebFetchRequest {
            url: url.to_string(),
            max_chars: parsed.max_chars,
            raw: parsed.raw,
            focus: parsed.focus,
            toc: parsed.toc,
            section: parsed.section,
            must_contain: parsed.must_contain,
            offset: parsed.offset,
            links: parsed.links,
            transcript: parsed.transcript.and_then(TranscriptArg::into_option),
            tier2: parsed.tier2,
        };

        let res = self.provider.fetch(req, ctx.cancel.clone()).await?;
        Ok(ToolOutput {
            content: res.content,
            is_error: res.is_error,
        })
    }
}

fn looks_like_html(s: &str) -> bool {
    let head: String = s.chars().take(256).collect::<String>().to_lowercase();
    head.contains("<!doctype html") || head.contains("<html") || head.contains("<body")
}

pub fn html_to_readable_text(html: &str) -> String {
    static RE_STRIP_BLOCKS: OnceLock<Regex> = OnceLock::new();
    static RE_TITLE: OnceLock<Regex> = OnceLock::new();
    static RE_LINK: OnceLock<Regex> = OnceLock::new();
    static RE_HEADING: OnceLock<Regex> = OnceLock::new();
    static RE_LI: OnceLock<Regex> = OnceLock::new();
    static RE_BLOCK: OnceLock<Regex> = OnceLock::new();
    static RE_TAGS: OnceLock<Regex> = OnceLock::new();
    static RE_SPACES: OnceLock<Regex> = OnceLock::new();
    static RE_BLANKS: OnceLock<Regex> = OnceLock::new();

    let re_strip = RE_STRIP_BLOCKS.get_or_init(|| {
        Regex::new(r"(?is)<(script|style|noscript|svg|head|iframe|template)\b[^>]*>.*?</(script|style|noscript|svg|head|iframe|template)>")
            .unwrap()
    });
    let re_title = RE_TITLE.get_or_init(|| Regex::new(r"(?is)<title[^>]*>(.*?)</title>").unwrap());
    let re_link = RE_LINK.get_or_init(|| {
        Regex::new(r#"(?is)<a\b[^>]*href\s*=\s*["']([^"']+)["'][^>]*>(.*?)</a>"#).unwrap()
    });
    let re_heading =
        RE_HEADING.get_or_init(|| Regex::new(r"(?is)<h([1-6])\b[^>]*>(.*?)</h[1-6]>").unwrap());
    let re_li = RE_LI.get_or_init(|| Regex::new(r"(?is)<li\b[^>]*>").unwrap());
    let re_block = RE_BLOCK.get_or_init(|| {
        Regex::new(r"(?is)</?(p|div|section|article|main|header|footer|nav|br|hr|tr|blockquote|pre|ul|ol|table)\b[^>]*>")
            .unwrap()
    });
    let re_tags = RE_TAGS.get_or_init(|| Regex::new(r"(?is)<[^>]+>").unwrap());
    let re_spaces = RE_SPACES.get_or_init(|| Regex::new(r"[ \t\r]+").unwrap());
    let re_blanks = RE_BLANKS.get_or_init(|| Regex::new(r"\n{3,}").unwrap());

    let title = re_title
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| decode_html_entities(re_tags.replace_all(m.as_str(), "").trim()))
        .filter(|t| !t.is_empty());

    let s = re_strip.replace_all(html, "\n");
    let s = re_heading.replace_all(&s, |caps: &regex::Captures| {
        let level: usize = caps
            .get(1)
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(2);
        let text = re_tags.replace_all(&caps[2], "");
        let hashes = "#".repeat(level.clamp(1, 6));
        format!("\n\n{hashes} {}\n\n", text.trim())
    });
    let s = re_link.replace_all(&s, |caps: &regex::Captures| {
        let href = caps[1].trim();
        let label = re_tags.replace_all(&caps[2], "").trim().to_string();
        if label.is_empty() || href.starts_with("javascript:") || href.starts_with('#') {
            label
        } else {
            format!("[{label}]({href})")
        }
    });
    let s = re_li.replace_all(&s, "\n- ");
    let s = re_block.replace_all(&s, "\n");
    let s = re_tags.replace_all(&s, "");
    let s = decode_html_entities(&s);

    let cleaned_lines: Vec<String> = s
        .lines()
        .map(|line| re_spaces.replace_all(line, " ").trim().to_string())
        .collect();
    let joined = re_blanks
        .replace_all(&cleaned_lines.join("\n"), "\n\n")
        .trim()
        .to_string();

    if let Some(t) = title {
        if joined.is_empty() {
            format!("# {t}")
        } else if !joined.starts_with(&format!("# {t}")) {
            format!("# {t}\n\n{joined}")
        } else {
            joined
        }
    } else {
        joined
    }
}

fn decode_html_entities(input: &str) -> String {
    static RE_NUM_DEC: OnceLock<Regex> = OnceLock::new();
    static RE_NUM_HEX: OnceLock<Regex> = OnceLock::new();

    let s = input
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'");

    let re_dec = RE_NUM_DEC.get_or_init(|| Regex::new(r"&#(\d+);").unwrap());
    let s = re_dec.replace_all(&s, |caps: &regex::Captures| {
        caps[1]
            .parse::<u32>()
            .ok()
            .and_then(char::from_u32)
            .map(|c| c.to_string())
            .unwrap_or_else(|| caps[0].to_string())
    });

    let re_hex = RE_NUM_HEX.get_or_init(|| Regex::new(r"(?i)&#x([0-9a-f]+);").unwrap());
    re_hex
        .replace_all(&s, |caps: &regex::Captures| {
            u32::from_str_radix(&caps[1], 16)
                .ok()
                .and_then(char::from_u32)
                .map(|c| c.to_string())
                .unwrap_or_else(|| caps[0].to_string())
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use tempfile::tempdir;

    #[test]
    fn extracts_readable_markdown_from_html() {
        let html = r#"
        <!doctype html>
        <html>
          <head><title>Zhermex &amp; Rust</title><style>body{color:red}</style></head>
          <body>
            <script>alert('hidden')</script>
            <h1>Welcome</h1>
            <p>Visit <a href="https://example.com">Example</a> for &quot;docs&quot;.</p>
            <ul><li>First item</li><li>Second item</li></ul>
          </body>
        </html>
        "#;
        let md = html_to_readable_text(html);
        assert!(md.contains("# Zhermex & Rust"));
        assert!(md.contains("# Welcome"));
        assert!(md.contains("[Example](https://example.com)"));
        assert!(md.contains("\"docs\""));
        assert!(md.contains("- First item"));
        assert!(!md.contains("alert('hidden')"));
        assert!(!md.contains("color:red"));
    }

    #[test]
    fn donsetch_builds_expected_cli_args() {
        let provider = DonsetchWebFetchProvider::new(
            "donsetch".to_string(),
            vec!["--lang".to_string(), "fr-FR".to_string()],
            BTreeMap::new(),
        );
        let args = provider.build_cli_args(&WebFetchRequest {
            url: "https://example.com/docs".to_string(),
            focus: Some("installation".to_string()),
            section: Some("s2".to_string()),
            must_contain: vec!["cargo".to_string()],
            max_chars: Some(8000),
            offset: Some(100),
            links: true,
            transcript: Some("fr".to_string()),
            tier2: Some("off".to_string()),
            ..Default::default()
        });
        assert_eq!(
            args,
            vec![
                "fetch",
                "https://example.com/docs",
                "--focus",
                "installation",
                "--section",
                "s2",
                "--must-contain",
                "cargo",
                "--max-chars",
                "8000",
                "--offset",
                "100",
                "--links",
                "--transcript=fr",
                "--tier2",
                "off",
                "--lang",
                "fr-FR",
            ]
        );
    }

    #[tokio::test]
    async fn donsetch_provider_executes_configured_binary_and_handles_missing_binary() {
        let dir = tempdir().unwrap();
        let script_path = dir.path().join("fake-donsetch.sh");
        std::fs::write(
            &script_path,
            "#!/usr/bin/env sh\necho \"MOCK_DONSETCH:$*:$TEST_ENV_VAR\"\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script_path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script_path, perms).unwrap();

        let cfg = WebFetchToolConfig {
            provider: WebFetchProviderKind::Donsetch,
            donsetch_command: script_path.to_string_lossy().into_owned(),
            donsetch_args: vec!["--tier2".to_string(), "off".to_string()],
        };
        let env = BTreeMap::from([("TEST_ENV_VAR".to_string(), "ok42".to_string())]);
        let tool = WebFetchTool::from_config(&cfg, env).expect("donsetch tool should build");
        assert!(tool.definition().description.contains("DonSeTch"));

        let ctx = ToolContext {
            profile_slug: "default".to_string(),
            workspace_dir: dir.path().to_path_buf(),
            session_id: None,
            run_id: None,
            cancel: CancellationToken::new(),
            on_output: None,
        };

        let out = tool
            .execute(
                &ctx,
                json!({
                    "url": "https://example.com",
                    "focus": "pricing",
                    "links": true
                }),
            )
            .await
            .unwrap();
        assert!(!out.is_error);
        assert_eq!(
            out.content,
            "MOCK_DONSETCH:fetch https://example.com --focus pricing --links --tier2 off:ok42"
        );

        let none_cfg = WebFetchToolConfig {
            provider: WebFetchProviderKind::None,
            ..Default::default()
        };
        assert!(WebFetchTool::from_config(&none_cfg, BTreeMap::new()).is_none());

        let missing_cfg = WebFetchToolConfig {
            provider: WebFetchProviderKind::Donsetch,
            donsetch_command: "definitely-not-a-real-donsetch-binary-xyz".to_string(),
            donsetch_args: vec![],
        };
        let missing_tool =
            WebFetchTool::from_config(&missing_cfg, BTreeMap::new()).expect("tool builds");
        let missing_out = missing_tool
            .execute(&ctx, json!({ "url": "https://example.com" }))
            .await
            .unwrap();
        assert!(missing_out.is_error);
        assert!(missing_out.content.contains("was not found in PATH"));
    }
}
