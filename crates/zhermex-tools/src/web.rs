use std::sync::OnceLock;
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use zhermex_core::traits::{Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};

const DEFAULT_MAX_CHARS: usize = 30_000;
const MAX_ALLOWED_CHARS: usize = 100_000;
const MAX_DOWNLOAD_BYTES: usize = 2 * 1024 * 1024;
const FETCH_TIMEOUT_SECS: u64 = 20;

pub struct WebFetchTool;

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
        ToolDefinition {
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

        let max_chars = parsed
            .max_chars
            .unwrap_or(DEFAULT_MAX_CHARS)
            .clamp(500, MAX_ALLOWED_CHARS);

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(FETCH_TIMEOUT_SECS))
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
            _ = ctx.cancel.cancelled() => {
                return Ok(ToolOutput {
                    content: "web_fetch cancelled".to_string(),
                    is_error: true,
                });
            }
            res = req_fut => match res {
                Ok(r) => r,
                Err(e) => {
                    return Ok(ToolOutput {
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
            _ = ctx.cancel.cancelled() => {
                return Ok(ToolOutput {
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
                    return Ok(ToolOutput {
                        content: format!("Error reading response body: {e}"),
                        is_error: true,
                    });
                }
            }
        }

        let raw_text = String::from_utf8_lossy(&bytes).into_owned();
        let mut body = if parsed.raw {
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

        Ok(ToolOutput {
            content: format!("{header}\n\n{body}"),
            is_error: !status.is_success(),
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
}
