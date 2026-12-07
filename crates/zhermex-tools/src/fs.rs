use std::path::{Path, PathBuf};

use async_trait::async_trait;
use grep_regex::RegexMatcherBuilder;
use grep_searcher::sinks::UTF8;
use grep_searcher::{BinaryDetection, SearcherBuilder};
use ignore::WalkBuilder;
use ignore::overrides::OverrideBuilder;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use zhermex_core::traits::{Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};

const MAX_READ_BYTES: usize = 256 * 1024;

pub fn resolve_path(workspace: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        workspace.join(p)
    }
}

/// Unique temp path in the same directory so concurrent writes to sibling files never collide.
fn tmp_path(target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    target.with_file_name(format!("{name}.{}.tmp", uuid::Uuid::now_v7()))
}

pub struct ReadFileTool;

#[derive(Deserialize)]
struct ReadFileArgs {
    path: String,
    start_line: Option<usize>,
    end_line: Option<usize>,
}

#[async_trait]
impl Tool for ReadFileTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "read_file".to_string(),
            description: "Read a UTF-8 text file with optional 1-based line range. Relative paths resolve against the profile workspace.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path (relative to workspace or absolute)" },
                    "start_line": { "type": "integer", "minimum": 1, "description": "Optional 1-based start line" },
                    "end_line": { "type": "integer", "minimum": 1, "description": "Optional 1-based inclusive end line" }
                },
                "required": ["path"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: ReadFileArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid read_file arguments: {e}")))?;
        let target = resolve_path(&ctx.workspace_dir, &parsed.path);

        let file = match tokio::fs::File::open(&target).await {
            Ok(f) => f,
            Err(e) => {
                return Ok(ToolOutput {
                    content: format!("Error reading {}: {e}", target.display()),
                    is_error: true,
                });
            }
        };

        // Stream line by line: reading a small range of a huge file never
        // loads the whole file into RAM (only the requested range is kept).
        let start = parsed.start_line.unwrap_or(1).max(1);
        let end_line = parsed.end_line;
        let mut reader = BufReader::new(file);
        let mut raw = String::new();
        let mut total = 0usize;
        let mut body = String::new();
        let mut truncated = false;
        loop {
            raw.clear();
            match reader.read_line(&mut raw).await {
                Ok(0) => break,
                Ok(_) => {
                    total += 1;
                    // Mirror `str::lines`: strip one trailing "\r\n" or "\n".
                    let text = if let Some(s) = raw.strip_suffix('\n') {
                        s.strip_suffix('\r').unwrap_or(s)
                    } else {
                        raw.as_str()
                    };
                    let in_range = total >= start
                        && end_line.is_none_or(|e| total <= e)
                        && body.len() <= MAX_READ_BYTES;
                    if in_range {
                        let formatted = format!("{:>5}: {}\n", total, text);
                        if body.len() + formatted.len() > MAX_READ_BYTES {
                            truncated = true;
                        } else {
                            body.push_str(&formatted);
                        }
                    }
                }
                Err(e) => {
                    return Ok(ToolOutput {
                        content: format!("Error reading {}: {e}", target.display()),
                        is_error: true,
                    });
                }
            }
        }

        let end = end_line.unwrap_or(total).min(total);

        if total == 0 {
            return Ok(ToolOutput {
                content: format!("[{} is empty]", target.display()),
                is_error: false,
            });
        }
        if start > total {
            return Ok(ToolOutput {
                content: format!(
                    "Requested start_line {start} exceeds file length ({total} lines)."
                ),
                is_error: true,
            });
        }
        if end < start {
            return Ok(ToolOutput {
                content: format!(
                    "Invalid line range: end_line {end} is before start_line {start} (file has {total} lines)."
                ),
                is_error: true,
            });
        }

        let mut out = format!(
            "File: {} (lines {start}-{end} of {total})\n",
            target.display()
        );
        out.push_str(&body);
        if truncated {
            out.push_str("\n[... output truncated; specify start_line/end_line to read more ...]");
        }

        Ok(ToolOutput {
            content: out,
            is_error: false,
        })
    }
}

pub struct WriteFileTool;

#[derive(Deserialize)]
struct WriteFileArgs {
    path: String,
    content: String,
}

#[async_trait]
impl Tool for WriteFileTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "write_file".to_string(),
            description:
                "Create or overwrite a file atomically, creating parent directories if needed."
                    .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Destination file path" },
                    "content": { "type": "string", "description": "Full text content to write" }
                },
                "required": ["path", "content"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: WriteFileArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid write_file arguments: {e}")))?;
        let target = resolve_path(&ctx.workspace_dir, &parsed.path);

        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let tmp = tmp_path(&target);
        tokio::fs::write(&tmp, parsed.content.as_bytes()).await?;
        tokio::fs::rename(&tmp, &target).await?;

        Ok(ToolOutput {
            content: format!(
                "Wrote {} bytes to {}",
                parsed.content.len(),
                target.display()
            ),
            is_error: false,
        })
    }
}

pub struct PatchFileTool;

#[derive(Deserialize)]
struct PatchFileArgs {
    path: String,
    old_text: String,
    new_text: String,
    #[serde(default)]
    replace_all: bool,
}

#[async_trait]
impl Tool for PatchFileTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "patch".to_string(),
            description: "Replace exact text inside a file. By default requires old_text to match uniquely unless replace_all=true.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path to patch" },
                    "old_text": { "type": "string", "description": "Exact existing text to replace" },
                    "new_text": { "type": "string", "description": "Replacement text" },
                    "replace_all": { "type": "boolean", "description": "Replace all occurrences (default false)" }
                },
                "required": ["path", "old_text", "new_text"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: PatchFileArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid patch arguments: {e}")))?;

        if parsed.old_text.is_empty() {
            return Ok(ToolOutput {
                content: "old_text must not be empty".to_string(),
                is_error: true,
            });
        }

        let target = resolve_path(&ctx.workspace_dir, &parsed.path);
        let original = match tokio::fs::read_to_string(&target).await {
            Ok(c) => c,
            Err(e) => {
                return Ok(ToolOutput {
                    content: format!("Error reading {}: {e}", target.display()),
                    is_error: true,
                });
            }
        };

        let count = original.matches(&parsed.old_text).count();
        if count == 0 {
            return Ok(ToolOutput {
                content: format!("old_text not found in {}", target.display()),
                is_error: true,
            });
        }
        if count > 1 && !parsed.replace_all {
            return Ok(ToolOutput {
                content: format!(
                    "old_text matched {count} times in {}; provide more surrounding context or set replace_all=true",
                    target.display()
                ),
                is_error: true,
            });
        }

        let updated = if parsed.replace_all {
            original.replace(&parsed.old_text, &parsed.new_text)
        } else {
            original.replacen(&parsed.old_text, &parsed.new_text, 1)
        };

        let tmp = tmp_path(&target);
        tokio::fs::write(&tmp, updated.as_bytes()).await?;
        tokio::fs::rename(&tmp, &target).await?;

        Ok(ToolOutput {
            content: format!(
                "Patched {} ({} occurrence{} replaced)",
                target.display(),
                if parsed.replace_all { count } else { 1 },
                if parsed.replace_all && count > 1 {
                    "s"
                } else {
                    ""
                }
            ),
            is_error: false,
        })
    }
}

pub struct SearchFilesTool;

#[derive(Deserialize)]
struct SearchFilesArgs {
    pattern: String,
    path: Option<String>,
    glob: Option<String>,
    max_results: Option<usize>,
}

#[async_trait]
impl Tool for SearchFilesTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "search_files".to_string(),
            description:
                "Fast regex text search across files (ripgrep engine, respects .gitignore)."
                    .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Regex pattern to search for" },
                    "path": { "type": "string", "description": "Directory or file to search (defaults to workspace)" },
                    "glob": { "type": "string", "description": "Optional file glob filter (e.g. '*.rs')" },
                    "max_results": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Max matching lines (default 100)" }
                },
                "required": ["pattern"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: SearchFilesArgs = serde_json::from_value(args).map_err(|e| {
            ZhermexError::Validation(format!("invalid search_files arguments: {e}"))
        })?;

        let root = parsed
            .path
            .as_deref()
            .map(|p| resolve_path(&ctx.workspace_dir, p))
            .unwrap_or_else(|| ctx.workspace_dir.clone());
        let max_results = parsed.max_results.unwrap_or(100).clamp(1, 500);
        let pattern = parsed.pattern;
        let glob = parsed.glob;

        let output = tokio::task::spawn_blocking(move || -> ToolOutput {
            let matcher = match RegexMatcherBuilder::new().case_smart(true).build(&pattern) {
                Ok(m) => m,
                Err(e) => {
                    return ToolOutput {
                        content: format!("Invalid regex pattern: {e}"),
                        is_error: true,
                    };
                }
            };

            let mut walk_builder = WalkBuilder::new(&root);
            walk_builder.hidden(false).git_ignore(true);

            if let Some(ref g) = glob {
                let mut overrides = OverrideBuilder::new(&root);
                if overrides.add(g).is_ok()
                    && let Ok(built) = overrides.build()
                {
                    walk_builder.overrides(built);
                }
            }

            let mut searcher = SearcherBuilder::new()
                .binary_detection(BinaryDetection::quit(b'\x00'))
                .line_number(true)
                .build();

            let mut matches = Vec::new();
            let mut hit_limit = false;

            for entry in walk_builder.build().flatten() {
                if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                    continue;
                }
                let file_path = entry.path().to_path_buf();
                let display_path = file_path
                    .strip_prefix(&root)
                    .unwrap_or(&file_path)
                    .display()
                    .to_string();

                let _ = searcher.search_path(
                    &matcher,
                    &file_path,
                    UTF8(|line_num, line| {
                        if matches.len() >= max_results {
                            hit_limit = true;
                            return Ok(false);
                        }
                        let trimmed = line.trim_end_matches(['\r', '\n']);
                        matches.push(format!("{display_path}:{line_num}: {trimmed}"));
                        Ok(true)
                    }),
                );

                if hit_limit {
                    break;
                }
            }

            if matches.is_empty() {
                ToolOutput {
                    content: "No matches found.".to_string(),
                    is_error: false,
                }
            } else {
                let mut text = matches.join("\n");
                if hit_limit {
                    text.push_str(&format!("\n[... truncated at {max_results} matches ...]"));
                }
                ToolOutput {
                    content: text,
                    is_error: false,
                }
            }
        })
        .await
        .map_err(|e| ZhermexError::Tool(format!("search task panicked: {e}")))?;

        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use tokio_util::sync::CancellationToken;

    fn test_ctx(dir: &Path) -> ToolContext {
        ToolContext {
            profile_slug: "default".to_string(),
            workspace_dir: dir.to_path_buf(),
            session_id: None,
            run_id: None,
            request_id: None,
            user_id: None,
            cancel: CancellationToken::new(),
            on_output: None,
        }
    }

    #[tokio::test]
    async fn write_read_patch_and_search_roundtrip() {
        let dir = tempdir().unwrap();
        let ctx = test_ctx(dir.path());

        let w = WriteFileTool
            .execute(
                &ctx,
                json!({"path": "notes/hello.txt", "content": "line 1\nhello world\nline 3\n"}),
            )
            .await
            .unwrap();
        assert!(!w.is_error);

        let p = PatchFileTool
            .execute(&ctx, json!({"path": "notes/hello.txt", "old_text": "hello world", "new_text": "hello zhermex"}))
            .await
            .unwrap();
        assert!(!p.is_error);

        let r = ReadFileTool
            .execute(
                &ctx,
                json!({"path": "notes/hello.txt", "start_line": 2, "end_line": 2}),
            )
            .await
            .unwrap();
        assert!(r.content.contains("hello zhermex"));

        let s = SearchFilesTool
            .execute(&ctx, json!({"pattern": "zhermex"}))
            .await
            .unwrap();
        assert!(s.content.contains("notes/hello.txt:2: hello zhermex"));
    }

    #[tokio::test]
    async fn read_file_rejects_invalid_line_ranges() {
        let dir = tempdir().unwrap();
        let ctx = test_ctx(dir.path());
        WriteFileTool
            .execute(&ctx, json!({"path": "r.txt", "content": "a\nb\nc"}))
            .await
            .unwrap();

        let reversed = ReadFileTool
            .execute(
                &ctx,
                json!({"path": "r.txt", "start_line": 3, "end_line": 1}),
            )
            .await
            .unwrap();
        assert!(reversed.is_error);
        assert!(reversed.content.contains("before start_line"));

        let start_past_end = ReadFileTool
            .execute(&ctx, json!({"path": "r.txt", "start_line": 99}))
            .await
            .unwrap();
        assert!(start_past_end.is_error);
        assert!(start_past_end.content.contains("exceeds file length"));

        let end_past_end = ReadFileTool
            .execute(
                &ctx,
                json!({"path": "r.txt", "start_line": 2, "end_line": 99}),
            )
            .await
            .unwrap();
        assert!(!end_past_end.is_error);
        assert!(end_past_end.content.contains("lines 2-3 of 3"));
    }

    #[tokio::test]
    async fn streaming_read_caps_output_and_keeps_partial_ranges_cheap() {
        let dir = tempdir().unwrap();
        let ctx = test_ctx(dir.path());
        let big_line = "x".repeat(200);
        let mut content = String::new();
        for i in 1..=2000 {
            content.push_str(&format!("line{i} {big_line}\n"));
        }
        WriteFileTool
            .execute(&ctx, json!({"path": "big.txt", "content": content}))
            .await
            .unwrap();

        // Reading lines 1-5 of a huge file returns only those lines.
        let slice = ReadFileTool
            .execute(
                &ctx,
                json!({"path": "big.txt", "start_line": 1, "end_line": 5}),
            )
            .await
            .unwrap();
        assert!(!slice.is_error);
        assert!(slice.content.contains("lines 1-5 of 2000"));
        assert!(slice.content.contains("line5"));
        assert!(!slice.content.contains("line6 "));
        assert!(slice.content.len() < 2_000);

        // Reading the whole file hits the byte cap with a truncation notice.
        let full = ReadFileTool
            .execute(&ctx, json!({"path": "big.txt"}))
            .await
            .unwrap();
        assert!(!full.is_error);
        assert!(
            full.content
                .contains("[... output truncated; specify start_line/end_line to read more ...]")
        );
        assert!(full.content.len() <= MAX_READ_BYTES + 200);
    }

    #[tokio::test]
    async fn streaming_read_handles_crlf_and_empty_files() {
        let dir = tempdir().unwrap();
        let ctx = test_ctx(dir.path());
        tokio::fs::write(dir.path().join("crlf.txt"), b"alpha\r\nbeta\r\ngamma")
            .await
            .unwrap();

        let r = ReadFileTool
            .execute(&ctx, json!({"path": "crlf.txt", "start_line": 2}))
            .await
            .unwrap();
        assert!(!r.is_error);
        assert!(r.content.contains("lines 2-3 of 3"));
        assert!(r.content.contains("beta"));
        assert!(!r.content.contains('\r'));

        tokio::fs::write(dir.path().join("empty.txt"), b"")
            .await
            .unwrap();
        let empty = ReadFileTool
            .execute(&ctx, json!({"path": "empty.txt"}))
            .await
            .unwrap();
        assert!(!empty.is_error);
        assert!(empty.content.contains("is empty"));
    }
}
