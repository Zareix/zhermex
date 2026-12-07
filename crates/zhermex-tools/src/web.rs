use std::collections::BTreeMap;
use std::process::Stdio;
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;
use zhermex_core::config::{
    WebFetchProviderKind, WebFetchToolConfig, WebSearchProviderKind, WebSearchToolConfig,
    interpolate_env, interpolate_env_with,
};
use zhermex_core::traits::{
    SearchResult, Tool, ToolContext, ToolDefinition, ToolOutput, WebFetchProvider, WebFetchRequest,
    WebFetchResult,
};
use zhermex_core::{Result, ZhermexError};

const DEFAULT_MAX_CHARS: usize = 30_000;
const MAX_ALLOWED_CHARS: usize = 100_000;
const MAX_DOWNLOAD_BYTES: usize = 2 * 1024 * 1024;
const BUILTIN_FETCH_TIMEOUT_SECS: u64 = 20;
const COMMAND_TIMEOUT_SECS: u64 = 90;
const MAX_COMMAND_OUTPUT_BYTES: usize = 2 * 1024 * 1024;

/// Shared pooled HTTP client (connection reuse across tool calls); timeouts and
/// user agents are set per request since they differ per provider.
static HTTP_CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .expect("failed to build shared HTTP client")
});

/// Splits a command string into `[program, arg1, arg2, ...]`, supporting single and double quotes.
pub fn split_command_line(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut has_token = false;

    for ch in input.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            has_token = true;
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                current.push(ch);
                has_token = true;
            }
            continue;
        }
        if in_double {
            match ch {
                '"' => in_double = false,
                '\\' => escaped = true,
                _ => {
                    current.push(ch);
                    has_token = true;
                }
            }
            continue;
        }

        match ch {
            '\\' => {
                escaped = true;
                has_token = true;
            }
            '\'' => {
                in_single = true;
                has_token = true;
            }
            '"' => {
                in_double = true;
                has_token = true;
            }
            c if c.is_whitespace() => {
                if has_token {
                    tokens.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            _ => {
                current.push(ch);
                has_token = true;
            }
        }
    }

    if has_token {
        tokens.push(current);
    }

    tokens
}

/// Result of running a command provider with capped stdout/stderr capture.
struct CapturedOutput {
    status: std::process::ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    /// True when a stream exceeded `MAX_COMMAND_OUTPUT_BYTES` (the child was
    /// then killed instead of being waited on forever).
    truncated: bool,
}

/// Waits for a spawned child while capping its stdout/stderr at
/// `MAX_COMMAND_OUTPUT_BYTES` instead of using unbounded `wait_with_output`.
async fn collect_capped_output(
    child: &mut tokio::process::Child,
) -> std::io::Result<CapturedOutput> {
    let out_fut = read_capped(child.stdout.take());
    let err_fut = read_capped(child.stderr.take());
    let ((stdout, out_trunc), (stderr, err_trunc)) = tokio::join!(out_fut, err_fut);
    let truncated = out_trunc || err_trunc;
    if truncated {
        // The child may block writing past the cap; release it instead of
        // waiting for the full timeout.
        child.start_kill()?;
    }
    let status = child.wait().await?;
    Ok(CapturedOutput {
        status,
        stdout,
        stderr,
        truncated,
    })
}

async fn read_capped<R: tokio::io::AsyncRead + Unpin>(reader: Option<R>) -> (Vec<u8>, bool) {
    let Some(reader) = reader else {
        return (Vec::new(), false);
    };
    // Read one extra byte so an overrun is detectable.
    let mut buf = Vec::new();
    let mut limited = reader.take((MAX_COMMAND_OUTPUT_BYTES + 1) as u64);
    let _ = limited.read_to_end(&mut buf).await;
    let truncated = buf.len() > MAX_COMMAND_OUTPUT_BYTES;
    buf.truncate(MAX_COMMAND_OUTPUT_BYTES);
    (buf, truncated)
}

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

        let req_fut = HTTP_CLIENT
            .get(url)
            .timeout(Duration::from_secs(BUILTIN_FETCH_TIMEOUT_SECS))
            .header(
                reqwest::header::USER_AGENT,
                "Zhermex/0.1 (+https://github.com/Zareix/zhermex)",
            )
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

/// Generic CLI command provider for `web_fetch`.
///
/// Supports `${URL}` interpolation inside `command` or `args`; if `${URL}` is omitted,
/// the requested URL is appended as the final argument. Also sets `ZHERMEX_FETCH_URL`.
pub struct CommandWebFetchProvider {
    command: String,
    args: Vec<String>,
    env: BTreeMap<String, String>,
}

impl CommandWebFetchProvider {
    pub fn new(command: String, args: Vec<String>, env: BTreeMap<String, String>) -> Self {
        Self { command, args, env }
    }

    pub fn build_invocation(&self, url: &str) -> Result<(String, Vec<String>)> {
        let mut raw_tokens = split_command_line(&self.command);
        for extra in &self.args {
            let trimmed = extra.trim();
            if !trimmed.is_empty() {
                raw_tokens.push(trimmed.to_string());
            }
        }

        if raw_tokens.is_empty() {
            return Err(ZhermexError::Config(
                "tools.web_fetch.command is empty; configure a command in Settings -> Web Fetch"
                    .to_string(),
            ));
        }

        let mut url_injected = false;
        let resolved: Vec<String> = raw_tokens
            .into_iter()
            .map(|token| {
                if token.contains("${URL}") {
                    url_injected = true;
                }
                interpolate_env_with(&token, |key| {
                    if key == "URL" {
                        Some(url.to_string())
                    } else {
                        std::env::var(key).ok()
                    }
                })
            })
            .collect();

        let program = resolved[0].clone();
        let mut args = resolved[1..].to_vec();
        if !url_injected {
            args.push(url.to_string());
        }

        Ok((program, args))
    }
}

#[async_trait]
impl WebFetchProvider for CommandWebFetchProvider {
    fn name(&self) -> &'static str {
        "command"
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

        let (program, args) = match self.build_invocation(url) {
            Ok(inv) => inv,
            Err(e) => {
                return Ok(WebFetchResult {
                    content: e.to_string(),
                    is_error: true,
                });
            }
        };

        let mut cmd = Command::new(&program);
        cmd.args(&args)
            .env("ZHERMEX_FETCH_URL", url)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        for (k, v) in &self.env {
            cmd.env(k, interpolate_env(v));
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(WebFetchResult {
                    content: format!(
                        "web_fetch command executable '{program}' was not found in PATH. Check `tools.web_fetch.command` in Settings."
                    ),
                    is_error: true,
                });
            }
            Err(e) => {
                return Ok(WebFetchResult {
                    content: format!("Failed to start web_fetch command '{program}': {e}"),
                    is_error: true,
                });
            }
        };

        let captured = tokio::select! {
            _ = cancel.cancelled() => {
                return Ok(WebFetchResult {
                    content: "web_fetch command cancelled".to_string(),
                    is_error: true,
                });
            }
            res = tokio::time::timeout(
                Duration::from_secs(COMMAND_TIMEOUT_SECS),
                collect_capped_output(&mut child),
            ) => {
                match res {
                    Ok(Ok(out)) => out,
                    Ok(Err(e)) => {
                        return Ok(WebFetchResult {
                            content: format!("Error waiting for web_fetch command: {e}"),
                            is_error: true,
                        });
                    }
                    Err(_) => {
                        return Ok(WebFetchResult {
                            content: format!("web_fetch command timed out after {COMMAND_TIMEOUT_SECS}s"),
                            is_error: true,
                        });
                    }
                }
            }
        };

        let stdout = String::from_utf8_lossy(&captured.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&captured.stderr).trim().to_string();

        if !captured.status.success() && !captured.truncated {
            let code = captured
                .status
                .code()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "signal".to_string());
            let mut msg = format!("web_fetch command exited with code {code}");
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

        let mut content = if !stdout.is_empty() {
            stdout
        } else if !stderr.is_empty() {
            stderr
        } else {
            "(empty response from web_fetch command)".to_string()
        };
        if captured.truncated {
            content.push_str("\n[... command output capped at 2 MiB ...]");
        }

        if content.chars().count() > max_chars {
            content = content.chars().take(max_chars).collect();
            content.push_str(&format!(
                "\n\n[... content truncated at {max_chars} chars ...]"
            ));
        }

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
            WebFetchProviderKind::Command => Some(Self {
                kind: WebFetchProviderKind::Command,
                provider: Arc::new(CommandWebFetchProvider::new(
                    cfg.command.clone(),
                    cfg.args.clone(),
                    env,
                )),
            }),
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
}

#[async_trait]
impl Tool for WebFetchTool {
    fn definition(&self) -> ToolDefinition {
        match self.kind {
            WebFetchProviderKind::Command => ToolDefinition {
                name: "web_fetch".to_string(),
                description: "Fetch a web page or URL using the profile's configured custom CLI fetch command and return its output.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "url": { "type": "string", "description": "Absolute http:// or https:// URL to fetch" },
                        "max_chars": { "type": "integer", "minimum": 500, "maximum": 100000, "description": "Maximum characters to return (default 30000)" }
                    },
                    "required": ["url"]
                }),
            },
            WebFetchProviderKind::Builtin | WebFetchProviderKind::None => ToolDefinition {
                name: "web_fetch".to_string(),
                description: "Fetch a web page or HTTP endpoint (GET) and extract readable text/markdown, JSON, or raw content. Use MCP tools if JS rendering or browser interaction is required.".to_string(),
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

// ---------------------------------------------------------------------------
// Web Search (`web_search`) — Builtin (DuckDuckGo HTML), HTTP, Command, None
// ---------------------------------------------------------------------------

const DEFAULT_SEARCH_LIMIT: usize = 8;
const MAX_SEARCH_LIMIT: usize = 20;
const SEARCH_TIMEOUT_SECS: u64 = 25;

pub fn url_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            _ => {
                out.push('%');
                out.push(hex_upper(b >> 4));
                out.push(hex_upper(b & 0x0f));
            }
        }
    }
    out
}

fn hex_upper(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'A' + (nibble - 10)) as char,
        _ => '0',
    }
}

pub fn url_decode_component(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (from_hex(bytes[i + 1]), from_hex(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn unwrap_duckduckgo_url(href: &str) -> String {
    let cleaned = decode_html_entities(href.trim());
    if let Some(idx) = cleaned.find("uddg=") {
        let rest = &cleaned[idx + 5..];
        let encoded = rest.split('&').next().unwrap_or(rest);
        let decoded = url_decode_component(encoded);
        if decoded.starts_with("http://") || decoded.starts_with("https://") {
            return decoded;
        }
    }
    if cleaned.starts_with("//") {
        format!("https:{cleaned}")
    } else {
        cleaned
    }
}

/// Parses search results from DuckDuckGo's HTML endpoint (`html.duckduckgo.com/html/`).
pub fn parse_duckduckgo_html_results(html: &str, limit: usize) -> Vec<SearchResult> {
    static RE_ANCHOR: OnceLock<Regex> = OnceLock::new();
    static RE_SNIPPET: OnceLock<Regex> = OnceLock::new();
    static RE_TAGS: OnceLock<Regex> = OnceLock::new();
    static RE_SPACES: OnceLock<Regex> = OnceLock::new();

    let re_anchor = RE_ANCHOR.get_or_init(|| {
        Regex::new(r#"(?is)<a\b[^>]*class="[^"]*result__a[^"]*"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#)
            .unwrap()
    });
    let re_snippet = RE_SNIPPET.get_or_init(|| {
        Regex::new(
            r#"(?is)<(?:a|div|span)\b[^>]*class="[^"]*result__snippet[^"]*"[^>]*>(.*?)</(?:a|div|span)>"#,
        )
        .unwrap()
    });
    let re_tags = RE_TAGS.get_or_init(|| Regex::new(r"(?is)<[^>]+>").unwrap());
    let re_spaces = RE_SPACES.get_or_init(|| Regex::new(r"\s+").unwrap());

    let clean = |raw: &str| -> String {
        let stripped = re_tags.replace_all(raw, "");
        let decoded = decode_html_entities(&stripped);
        re_spaces.replace_all(&decoded, " ").trim().to_string()
    };

    let anchors: Vec<_> = re_anchor.captures_iter(html).collect();
    let snippets: Vec<String> = re_snippet
        .captures_iter(html)
        .map(|c| clean(&c[1]))
        .collect();

    let mut results = Vec::new();
    for (idx, cap) in anchors.into_iter().enumerate() {
        if results.len() >= limit {
            break;
        }
        let url = unwrap_duckduckgo_url(&cap[1]);
        if !url.starts_with("http://") && !url.starts_with("https://") {
            continue;
        }
        // Skip DuckDuckGo ad redirects
        if url.contains("duckduckgo.com/y.js") {
            continue;
        }
        let title = clean(&cap[2]);
        if title.is_empty() {
            continue;
        }
        let snippet = snippets.get(idx).cloned().unwrap_or_default();
        results.push(SearchResult {
            title,
            url,
            snippet,
        });
    }
    results
}

/// Extracts `Vec<SearchResult>` from common JSON search API schemas
/// (SearXNG `results`, Tavily/Exa `results`, Brave `web.results`, Serper `organic`,
/// SerpApi `organic_results`, Firecrawl/Kagi `data`, or top-level JSON array).
pub fn extract_json_search_results(value: &Value, limit: usize) -> Option<Vec<SearchResult>> {
    let items = value
        .as_array()
        .or_else(|| value.get("results").and_then(Value::as_array))
        .or_else(|| {
            value
                .get("web")
                .and_then(|w| w.get("results"))
                .and_then(Value::as_array)
        })
        .or_else(|| value.get("organic").and_then(Value::as_array))
        .or_else(|| value.get("organic_results").and_then(Value::as_array))
        .or_else(|| value.get("data").and_then(Value::as_array))?;

    let mut out = Vec::new();
    for item in items.iter().take(limit) {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let url = ["url", "link", "href"]
            .iter()
            .find_map(|k| obj.get(*k).and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let Some(url) = url else {
            continue;
        };
        let title = ["title", "name"]
            .iter()
            .find_map(|k| obj.get(*k).and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(url);
        let snippet = ["content", "snippet", "description", "text", "summary"]
            .iter()
            .find_map(|k| obj.get(*k).and_then(Value::as_str))
            .map(str::trim)
            .unwrap_or("");
        out.push(SearchResult {
            title: title.to_string(),
            url: url.to_string(),
            snippet: snippet.to_string(),
        });
    }

    if out.is_empty() && !items.is_empty() {
        return None;
    }
    Some(out)
}

pub fn format_search_results(query: &str, results: &[SearchResult]) -> String {
    if results.is_empty() {
        return format!("No web search results found for: {query}");
    }
    let mut lines = vec![format!("Search results for \"{query}\":\n")];
    for (i, r) in results.iter().enumerate() {
        lines.push(format!("{}. **{}**\n   {}", i + 1, r.title, r.url));
        if !r.snippet.is_empty() {
            lines.push(format!("   {}", r.snippet));
        }
    }
    lines.join("\n")
}

/// Built-in keyless web search using DuckDuckGo HTML endpoint.
pub struct BuiltinSearchProvider;

impl BuiltinSearchProvider {
    pub async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>> {
        let resp = HTTP_CLIENT
            .post("https://html.duckduckgo.com/html/")
            .timeout(Duration::from_secs(SEARCH_TIMEOUT_SECS))
            .header(
                reqwest::header::USER_AGENT,
                "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            )
            .header(
                reqwest::header::ACCEPT,
                "text/html,application/xhtml+xml;q=0.9,*/*;q=0.8",
            )
            .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9")
            .form(&[("q", query), ("kl", "")])
            .send()
            .await
            .map_err(|e| ZhermexError::Tool(format!("DuckDuckGo search request failed: {e}")))?;

        let status = resp.status();
        let html = resp
            .text()
            .await
            .map_err(|e| ZhermexError::Tool(format!("failed to read search response: {e}")))?;

        if !status.is_success() && status.as_u16() != 202 {
            return Err(ZhermexError::Tool(format!(
                "DuckDuckGo search returned HTTP {}",
                status.as_u16()
            )));
        }

        let results = parse_duckduckgo_html_results(&html, limit);
        if results.is_empty()
            && (html.contains("anomaly-modal")
                || html.contains("Unfortunately, bots use DuckDuckGo"))
        {
            return Err(ZhermexError::Tool(
                "DuckDuckGo rate-limited this request. Consider configuring an HTTP search endpoint (SearXNG, Brave, Tavily) or MCP search server in Settings -> Web.".to_string(),
            ));
        }

        Ok(results)
    }
}

/// Generic HTTP web search provider (`GET` or `POST`, URL/body templates, headers, smart JSON/HTML parsing).
pub struct HttpSearchProvider {
    method: String,
    url_template: String,
    headers: BTreeMap<String, String>,
    body_template: Option<String>,
    env: BTreeMap<String, String>,
}

impl HttpSearchProvider {
    pub fn new(
        method: String,
        url_template: String,
        headers: BTreeMap<String, String>,
        body_template: Option<String>,
        env: BTreeMap<String, String>,
    ) -> Self {
        Self {
            method: if method.trim().is_empty() {
                "GET".to_string()
            } else {
                method.trim().to_ascii_uppercase()
            },
            url_template,
            headers,
            body_template,
            env,
        }
    }

    fn lookup_env(&self, key: &str) -> Option<String> {
        if let Some(val) = self.env.get(key) {
            return Some(interpolate_env(val));
        }
        std::env::var(key).ok()
    }

    pub fn build_url(&self, query: &str, limit: usize) -> Result<String> {
        let tpl = self.url_template.trim();
        if tpl.is_empty() {
            return Err(ZhermexError::Config(
                "tools.web_search.url is empty; configure a search URL in Settings -> Web"
                    .to_string(),
            ));
        }
        let encoded_query = url_encode_component(query);
        let has_query_placeholder = tpl.contains("${QUERY}");
        let mut url = interpolate_env_with(tpl, |key| match key {
            "QUERY" => Some(encoded_query.clone()),
            "LIMIT" => Some(limit.to_string()),
            other => self.lookup_env(other),
        });
        if !has_query_placeholder && self.method == "GET" {
            let sep = if url.contains('?') { '&' } else { '?' };
            url.push(sep);
            url.push_str("q=");
            url.push_str(&encoded_query);
        }
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err(ZhermexError::Config(format!(
                "tools.web_search.url must resolve to an http:// or https:// URL (got '{url}')"
            )));
        }
        Ok(url)
    }

    pub fn build_body(&self, query: &str, limit: usize) -> Option<String> {
        let tpl = self.body_template.as_deref()?.trim();
        if tpl.is_empty() {
            return None;
        }
        // JSON-escape the query content (without outer quotes) so `"${QUERY}"` inside JSON templates is always safe.
        let json_escaped_query = serde_json::to_string(query)
            .ok()
            .and_then(|s| {
                s.strip_prefix('"')
                    .and_then(|x| x.strip_suffix('"'))
                    .map(ToString::to_string)
            })
            .unwrap_or_else(|| query.to_string());
        Some(interpolate_env_with(tpl, |key| match key {
            "QUERY" => Some(json_escaped_query.clone()),
            "LIMIT" => Some(limit.to_string()),
            other => self.lookup_env(other),
        }))
    }

    pub async fn execute_formatted(
        &self,
        query: &str,
        limit: usize,
        cancel: CancellationToken,
    ) -> Result<ToolOutput> {
        let url = match self.build_url(query, limit) {
            Ok(u) => u,
            Err(e) => {
                return Ok(ToolOutput {
                    content: e.to_string(),
                    is_error: true,
                });
            }
        };

        let method = reqwest::Method::from_bytes(self.method.as_bytes()).map_err(|_| {
            ZhermexError::Config(format!("invalid tools.web_search.method '{}'", self.method))
        })?;

        let mut req = HTTP_CLIENT
            .request(method, &url)
            .timeout(Duration::from_secs(SEARCH_TIMEOUT_SECS))
            .header(
                reqwest::header::USER_AGENT,
                "Zhermex/0.1 (+https://github.com/Zareix/zhermex)",
            );
        let mut has_content_type = false;
        for (k, v) in &self.headers {
            if k.eq_ignore_ascii_case("content-type") {
                has_content_type = true;
            }
            let resolved_val = interpolate_env_with(v, |key| self.lookup_env(key));
            req = req.header(k, resolved_val);
        }

        if let Some(body) = self.build_body(query, limit) {
            if !has_content_type && body.trim_start().starts_with('{') {
                req = req.header(reqwest::header::CONTENT_TYPE, "application/json");
            }
            req = req.body(body);
        }

        let resp = tokio::select! {
            _ = cancel.cancelled() => {
                return Ok(ToolOutput {
                    content: "web_search cancelled".to_string(),
                    is_error: true,
                });
            }
            res = req.send() => match res {
                Ok(r) => r,
                Err(e) => {
                    return Ok(ToolOutput {
                        content: format!("HTTP search request failed: {e}"),
                        is_error: true,
                    });
                }
            }
        };

        let status = resp.status();
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_lowercase();

        let text = tokio::select! {
            _ = cancel.cancelled() => {
                return Ok(ToolOutput {
                    content: "web_search cancelled".to_string(),
                    is_error: true,
                });
            }
            res = resp.text() => match res {
                Ok(t) => t,
                Err(e) => {
                    return Ok(ToolOutput {
                        content: format!("Failed to read HTTP search response: {e}"),
                        is_error: true,
                    });
                }
            }
        };

        if !status.is_success() {
            let preview: String = text.chars().take(1000).collect();
            return Ok(ToolOutput {
                content: format!(
                    "HTTP search returned status {}:\n{preview}",
                    status.as_u16()
                ),
                is_error: true,
            });
        }

        let looks_json = content_type.contains("json")
            || text.trim_start().starts_with('{')
            || text.trim_start().starts_with('[');
        if looks_json && let Ok(json_val) = serde_json::from_str::<Value>(&text) {
            if let Some(results) = extract_json_search_results(&json_val, limit) {
                return Ok(ToolOutput {
                    content: format_search_results(query, &results),
                    is_error: false,
                });
            }
            let mut pretty = serde_json::to_string_pretty(&json_val).unwrap_or(text);
            if pretty.chars().count() > DEFAULT_MAX_CHARS {
                pretty = pretty.chars().take(DEFAULT_MAX_CHARS).collect();
                pretty.push_str("\n\n[... truncated ...]");
            }
            return Ok(ToolOutput {
                content: pretty,
                is_error: false,
            });
        }

        let mut body = if content_type.contains("html") || looks_like_html(&text) {
            html_to_readable_text(&text)
        } else {
            text
        };
        if body.chars().count() > DEFAULT_MAX_CHARS {
            body = body.chars().take(DEFAULT_MAX_CHARS).collect();
            body.push_str("\n\n[... truncated ...]");
        }
        Ok(ToolOutput {
            content: body,
            is_error: false,
        })
    }
}

/// Generic CLI command provider for `web_search`.
pub struct CommandSearchProvider {
    command: String,
    args: Vec<String>,
    env: BTreeMap<String, String>,
}

impl CommandSearchProvider {
    pub fn new(command: String, args: Vec<String>, env: BTreeMap<String, String>) -> Self {
        Self { command, args, env }
    }

    pub fn build_invocation(&self, query: &str, limit: usize) -> Result<(String, Vec<String>)> {
        let mut raw_tokens = split_command_line(&self.command);
        for extra in &self.args {
            let trimmed = extra.trim();
            if !trimmed.is_empty() {
                raw_tokens.push(trimmed.to_string());
            }
        }

        if raw_tokens.is_empty() {
            return Err(ZhermexError::Config(
                "tools.web_search.command is empty; configure a command in Settings -> Web"
                    .to_string(),
            ));
        }

        let mut query_injected = false;
        let resolved: Vec<String> = raw_tokens
            .into_iter()
            .map(|token| {
                if token.contains("${QUERY}") {
                    query_injected = true;
                }
                interpolate_env_with(&token, |key| match key {
                    "QUERY" => Some(query.to_string()),
                    "LIMIT" => Some(limit.to_string()),
                    other => std::env::var(other).ok(),
                })
            })
            .collect();

        let program = resolved[0].clone();
        let mut args = resolved[1..].to_vec();
        if !query_injected {
            args.push(query.to_string());
        }

        Ok((program, args))
    }

    pub async fn execute_formatted(
        &self,
        query: &str,
        limit: usize,
        cancel: CancellationToken,
    ) -> Result<ToolOutput> {
        let (program, args) = match self.build_invocation(query, limit) {
            Ok(inv) => inv,
            Err(e) => {
                return Ok(ToolOutput {
                    content: e.to_string(),
                    is_error: true,
                });
            }
        };

        let mut cmd = Command::new(&program);
        cmd.args(&args)
            .env("ZHERMEX_SEARCH_QUERY", query)
            .env("ZHERMEX_SEARCH_LIMIT", limit.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        for (k, v) in &self.env {
            cmd.env(k, interpolate_env(v));
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(ToolOutput {
                    content: format!(
                        "web_search command executable '{program}' was not found in PATH. Check `tools.web_search.command` in Settings -> Web."
                    ),
                    is_error: true,
                });
            }
            Err(e) => {
                return Ok(ToolOutput {
                    content: format!("Failed to start web_search command '{program}': {e}"),
                    is_error: true,
                });
            }
        };

        let captured = tokio::select! {
            _ = cancel.cancelled() => {
                return Ok(ToolOutput {
                    content: "web_search command cancelled".to_string(),
                    is_error: true,
                });
            }
            res = tokio::time::timeout(
                Duration::from_secs(COMMAND_TIMEOUT_SECS),
                collect_capped_output(&mut child),
            ) => {
                match res {
                    Ok(Ok(out)) => out,
                    Ok(Err(e)) => {
                        return Ok(ToolOutput {
                            content: format!("Error waiting for web_search command: {e}"),
                            is_error: true,
                        });
                    }
                    Err(_) => {
                        return Ok(ToolOutput {
                            content: format!("web_search command timed out after {COMMAND_TIMEOUT_SECS}s"),
                            is_error: true,
                        });
                    }
                }
            }
        };

        let stdout = String::from_utf8_lossy(&captured.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&captured.stderr).trim().to_string();

        if !captured.status.success() && !captured.truncated {
            let code = captured
                .status
                .code()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "signal".to_string());
            let mut msg = format!("web_search command exited with code {code}");
            if !stderr.is_empty() {
                msg.push_str("\n\n");
                msg.push_str(&stderr);
            }
            if !stdout.is_empty() {
                msg.push_str("\n\n");
                msg.push_str(&stdout);
            }
            return Ok(ToolOutput {
                content: msg,
                is_error: true,
            });
        }

        if let Ok(json_val) = serde_json::from_str::<Value>(&stdout)
            && let Some(results) = extract_json_search_results(&json_val, limit)
        {
            return Ok(ToolOutput {
                content: format_search_results(query, &results),
                is_error: false,
            });
        }

        let mut content = if !stdout.is_empty() {
            stdout
        } else if !stderr.is_empty() {
            stderr
        } else {
            "(empty response from web_search command)".to_string()
        };
        if captured.truncated {
            content.push_str("\n[... command output capped at 2 MiB ...]");
        }
        if content.chars().count() > DEFAULT_MAX_CHARS {
            content = content.chars().take(DEFAULT_MAX_CHARS).collect();
            content.push_str("\n\n[... truncated ...]");
        }

        Ok(ToolOutput {
            content,
            is_error: false,
        })
    }
}

enum WebSearchBackend {
    Builtin(BuiltinSearchProvider),
    Http(HttpSearchProvider),
    Command(CommandSearchProvider),
}

/// Agent `web_search` tool backed by the configured provider (`builtin`, `http`, `command`).
pub struct WebSearchTool {
    backend: WebSearchBackend,
}

impl WebSearchTool {
    pub fn from_config(cfg: &WebSearchToolConfig, env: BTreeMap<String, String>) -> Option<Self> {
        match cfg.provider {
            WebSearchProviderKind::None => None,
            WebSearchProviderKind::Builtin => Some(Self {
                backend: WebSearchBackend::Builtin(BuiltinSearchProvider),
            }),
            WebSearchProviderKind::Http => Some(Self {
                backend: WebSearchBackend::Http(HttpSearchProvider::new(
                    cfg.method.clone(),
                    cfg.url.clone(),
                    cfg.headers.clone(),
                    cfg.body_template.clone(),
                    env,
                )),
            }),
            WebSearchProviderKind::Command => Some(Self {
                backend: WebSearchBackend::Command(CommandSearchProvider::new(
                    cfg.command.clone(),
                    cfg.args.clone(),
                    env,
                )),
            }),
        }
    }
}

#[derive(Deserialize)]
struct WebSearchArgs {
    query: String,
    #[serde(default)]
    limit: Option<usize>,
}

#[async_trait]
impl Tool for WebSearchTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "web_search".to_string(),
            description: "Search the web for up-to-date information and return ranked results (title, URL, snippet). Follow up with `web_fetch` to read specific URLs in full.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search query" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 20, "description": "Maximum number of results to return (default 8)" }
                },
                "required": ["query"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: WebSearchArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid web_search arguments: {e}")))?;
        let query = parsed.query.trim();
        if query.is_empty() {
            return Ok(ToolOutput {
                content: "web_search requires a non-empty query".to_string(),
                is_error: true,
            });
        }
        let limit = parsed
            .limit
            .unwrap_or(DEFAULT_SEARCH_LIMIT)
            .clamp(1, MAX_SEARCH_LIMIT);

        match &self.backend {
            WebSearchBackend::Builtin(provider) => {
                let res = tokio::select! {
                    _ = ctx.cancel.cancelled() => {
                        return Ok(ToolOutput {
                            content: "web_search cancelled".to_string(),
                            is_error: true,
                        });
                    }
                    r = provider.search(query, limit) => r,
                };
                match res {
                    Ok(items) => Ok(ToolOutput {
                        content: format_search_results(query, &items),
                        is_error: false,
                    }),
                    Err(e) => Ok(ToolOutput {
                        content: e.to_string(),
                        is_error: true,
                    }),
                }
            }
            WebSearchBackend::Http(provider) => {
                provider
                    .execute_formatted(query, limit, ctx.cancel.clone())
                    .await
            }
            WebSearchBackend::Command(provider) => {
                provider
                    .execute_formatted(query, limit, ctx.cancel.clone())
                    .await
            }
        }
    }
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
    fn command_provider_splits_and_interpolates_url_placeholder() {
        // Appends URL when ${URL} is omitted
        let p1 = CommandWebFetchProvider::new(
            "npx -y donsetch fetch".to_string(),
            vec!["--links".to_string()],
            BTreeMap::new(),
        );
        let (prog1, args1) = p1.build_invocation("https://example.com").unwrap();
        assert_eq!(prog1, "npx");
        assert_eq!(
            args1,
            vec!["-y", "donsetch", "fetch", "--links", "https://example.com"]
        );

        // Interpolates ${URL} in place when present
        let p2 = CommandWebFetchProvider::new(
            "defuddle parse ${URL} --md".to_string(),
            vec![],
            BTreeMap::new(),
        );
        let (prog2, args2) = p2.build_invocation("https://example.com/a").unwrap();
        assert_eq!(prog2, "defuddle");
        assert_eq!(args2, vec!["parse", "https://example.com/a", "--md"]);
    }

    #[tokio::test]
    async fn command_provider_executes_and_handles_missing_binary() {
        let dir = tempdir().unwrap();
        let script_path = dir.path().join("fake-fetch.sh");
        std::fs::write(
            &script_path,
            "#!/usr/bin/env sh\necho \"MOCK_CMD:$*:$ZHERMEX_FETCH_URL:$TEST_ENV_VAR\"\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script_path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script_path, perms).unwrap();

        let cfg = WebFetchToolConfig {
            provider: WebFetchProviderKind::Command,
            command: format!("sh '{}' --mode md ${{URL}}", script_path.display()),
            args: vec!["--extra".to_string()],
        };
        let env = BTreeMap::from([("TEST_ENV_VAR".to_string(), "ok42".to_string())]);
        let tool = WebFetchTool::from_config(&cfg, env).expect("command tool should build");

        let ctx = ToolContext {
            profile_slug: "default".to_string(),
            workspace_dir: dir.path().to_path_buf(),
            session_id: None,
            run_id: None,
            request_id: None,
            user_id: None,
            cancel: CancellationToken::new(),
            on_output: None,
        };

        let out = tool
            .execute(&ctx, json!({ "url": "https://example.com" }))
            .await
            .unwrap();
        assert!(!out.is_error);
        assert_eq!(
            out.content,
            "MOCK_CMD:--mode md https://example.com --extra:https://example.com:ok42"
        );

        let none_cfg = WebFetchToolConfig {
            provider: WebFetchProviderKind::None,
            ..Default::default()
        };
        assert!(WebFetchTool::from_config(&none_cfg, BTreeMap::new()).is_none());

        let missing_cfg = WebFetchToolConfig {
            provider: WebFetchProviderKind::Command,
            command: "definitely-not-a-real-fetch-binary-xyz".to_string(),
            args: vec![],
        };
        let missing_tool =
            WebFetchTool::from_config(&missing_cfg, BTreeMap::new()).expect("tool builds");
        let missing_out = missing_tool
            .execute(&ctx, json!({ "url": "https://example.com" }))
            .await
            .unwrap();
        assert!(missing_out.is_error);
        assert!(missing_out.content.contains("was not found"));
    }

    #[test]
    fn parses_duckduckgo_html_and_unwraps_redirect_urls() {
        let html = r#"
        <div class="result">
          <a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fdocs.rs%2Ftokio%2Flatest&amp;rut=abc">Tokio &amp; Async</a>
          <a class="result__snippet">An event-driven <b>runtime</b> for Rust.</a>
        </div>
        <div class="result">
          <a class="result__a" href="https://duckduckgo.com/y.js?ad=1">Sponsored Ad</a>
          <a class="result__snippet">Skip me</a>
        </div>
        <div class="result">
          <a class="result__a" href="https://example.org/guide">Example Guide</a>
          <div class="result__snippet">Second snippet.</div>
        </div>
        "#;
        let res = parse_duckduckgo_html_results(html, 5);
        assert_eq!(res.len(), 2);
        assert_eq!(res[0].title, "Tokio & Async");
        assert_eq!(res[0].url, "https://docs.rs/tokio/latest");
        assert_eq!(res[0].snippet, "An event-driven runtime for Rust.");
        assert_eq!(res[1].url, "https://example.org/guide");
    }

    #[test]
    fn http_search_builds_urls_bodies_and_extracts_common_json_schemas() {
        // GET with ${QUERY} + ${LIMIT}
        let brave = HttpSearchProvider::new(
            "GET".to_string(),
            "https://api.search.brave.com/res/v1/web/search?q=${QUERY}&count=${LIMIT}".to_string(),
            BTreeMap::new(),
            None,
            BTreeMap::new(),
        );
        assert_eq!(
            brave.build_url("rust async & tokio", 5).unwrap(),
            "https://api.search.brave.com/res/v1/web/search?q=rust%20async%20%26%20tokio&count=5"
        );

        // GET without ${QUERY} auto-appends q=
        let searx = HttpSearchProvider::new(
            "GET".to_string(),
            "https://searx.example.com/search?format=json".to_string(),
            BTreeMap::new(),
            None,
            BTreeMap::new(),
        );
        assert_eq!(
            searx.build_url("hello world", 8).unwrap(),
            "https://searx.example.com/search?format=json&q=hello%20world"
        );

        // POST JSON body safely escapes quotes
        let tavily = HttpSearchProvider::new(
            "POST".to_string(),
            "https://api.tavily.com/search".to_string(),
            BTreeMap::new(),
            Some(r#"{"query":"${QUERY}","max_results":${LIMIT}}"#.to_string()),
            BTreeMap::new(),
        );
        let body = tavily.build_body(r#"rust "async""#, 6).unwrap();
        let parsed: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(parsed["query"], r#"rust "async""#);
        assert_eq!(parsed["max_results"], 6);

        // Brave web.results[] extraction
        let brave_json = json!({
            "web": {
                "results": [
                    { "title": "Rust Lang", "url": "https://www.rust-lang.org", "description": "Fast & safe" }
                ]
            }
        });
        let extracted = extract_json_search_results(&brave_json, 5).unwrap();
        assert_eq!(extracted.len(), 1);
        assert_eq!(extracted[0].title, "Rust Lang");
        assert_eq!(extracted[0].snippet, "Fast & safe");

        // Serper organic[] extraction
        let serper_json = json!({
            "organic": [
                { "title": "Axum", "link": "https://github.com/tokio-rs/axum", "snippet": "Web framework" }
            ]
        });
        let extracted2 = extract_json_search_results(&serper_json, 5).unwrap();
        assert_eq!(extracted2[0].url, "https://github.com/tokio-rs/axum");
    }

    #[tokio::test]
    async fn command_search_provider_executes_and_formats_json_or_text() {
        let dir = tempdir().unwrap();
        let script_path = dir.path().join("fake-search.sh");
        std::fs::write(
            &script_path,
            "#!/usr/bin/env sh\nprintf '[{\"title\":\"Result for %s\",\"url\":\"https://example.com\",\"snippet\":\"limit=%s\"}]' \"$ZHERMEX_SEARCH_QUERY\" \"$ZHERMEX_SEARCH_LIMIT\"\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script_path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script_path, perms).unwrap();

        let cfg = WebSearchToolConfig {
            provider: WebSearchProviderKind::Command,
            command: format!("sh '{}'", script_path.display()),
            ..Default::default()
        };
        let tool = WebSearchTool::from_config(&cfg, BTreeMap::new()).expect("tool builds");
        let ctx = ToolContext {
            profile_slug: "default".to_string(),
            workspace_dir: dir.path().to_path_buf(),
            session_id: None,
            run_id: None,
            request_id: None,
            user_id: None,
            cancel: CancellationToken::new(),
            on_output: None,
        };

        let out = tool
            .execute(&ctx, json!({ "query": "zhermex", "limit": 3 }))
            .await
            .unwrap();
        assert!(!out.is_error);
        assert!(out.content.contains("Result for zhermex"));
        assert!(out.content.contains("limit=3"));

        let none_cfg = WebSearchToolConfig {
            provider: WebSearchProviderKind::None,
            ..Default::default()
        };
        assert!(WebSearchTool::from_config(&none_cfg, BTreeMap::new()).is_none());
    }
}
