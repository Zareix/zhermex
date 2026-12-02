use std::collections::BTreeMap;
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use zhermex_core::config::{ExecuteCodeToolConfig, TerminalToolConfig, interpolate_env};
use zhermex_core::traits::{Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};

use crate::fs::resolve_path;

pub struct TerminalTool {
    config: TerminalToolConfig,
    profile_env: BTreeMap<String, String>,
}

impl TerminalTool {
    pub fn new(config: TerminalToolConfig, profile_env: BTreeMap<String, String>) -> Self {
        Self {
            config,
            profile_env,
        }
    }
}

#[derive(Deserialize)]
struct TerminalArgs {
    command: String,
    cwd: Option<String>,
    timeout_secs: Option<u64>,
}

#[async_trait]
impl Tool for TerminalTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "terminal".to_string(),
            description: "Run a shell command in the profile workspace (with profile env vars). Streams stdout/stderr live.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Shell command executed via sh -c" },
                    "cwd": { "type": "string", "description": "Optional working directory (relative to workspace or absolute)" },
                    "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 600, "description": "Optional timeout in seconds" }
                },
                "required": ["command"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: TerminalArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid terminal arguments: {e}")))?;

        let cwd = parsed
            .cwd
            .as_deref()
            .map(|c| resolve_path(&ctx.workspace_dir, c))
            .unwrap_or_else(|| ctx.workspace_dir.clone());
        let timeout_secs = parsed
            .timeout_secs
            .unwrap_or(self.config.timeout_secs)
            .clamp(1, 600);

        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(&parsed.command).current_dir(&cwd);
        apply_profile_env(&mut cmd, &self.profile_env);

        run_command_streaming(
            cmd,
            ctx,
            Duration::from_secs(timeout_secs),
            self.config.max_output_bytes,
        )
        .await
    }
}

pub struct ExecuteCodeTool {
    config: ExecuteCodeToolConfig,
    max_output_bytes: usize,
    profile_env: BTreeMap<String, String>,
}

impl ExecuteCodeTool {
    pub fn new(
        config: ExecuteCodeToolConfig,
        max_output_bytes: usize,
        profile_env: BTreeMap<String, String>,
    ) -> Self {
        Self {
            config,
            max_output_bytes,
            profile_env,
        }
    }
}

#[derive(Deserialize)]
struct ExecuteCodeArgs {
    code: String,
    runner: Option<String>,
    timeout_secs: Option<u64>,
}

#[async_trait]
impl Tool for ExecuteCodeTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "execute_code".to_string(),
            description: "Execute a Python script inside the profile workspace with profile environment variables.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "code": { "type": "string", "description": "Python source code to execute" },
                    "runner": { "type": "string", "description": "Optional runner override ('python3' or 'uv')" },
                    "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 600, "description": "Optional timeout in seconds" }
                },
                "required": ["code"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: ExecuteCodeArgs = serde_json::from_value(args).map_err(|e| {
            ZhermexError::Validation(format!("invalid execute_code arguments: {e}"))
        })?;

        let runner = parsed
            .runner
            .as_deref()
            .unwrap_or(&self.config.runner)
            .trim();
        let timeout_secs = parsed
            .timeout_secs
            .unwrap_or(self.config.timeout_secs)
            .clamp(1, 600);

        let mut cmd = if runner == "uv" {
            let mut c = Command::new("uv");
            c.args(["run", "python", "-c", &parsed.code]);
            c
        } else {
            let bin = if runner.is_empty() { "python3" } else { runner };
            let mut c = Command::new(bin);
            c.args(["-c", &parsed.code]);
            c
        };
        cmd.current_dir(&ctx.workspace_dir);
        apply_profile_env(&mut cmd, &self.profile_env);

        run_command_streaming(
            cmd,
            ctx,
            Duration::from_secs(timeout_secs),
            self.max_output_bytes,
        )
        .await
    }
}

fn apply_profile_env(cmd: &mut Command, profile_env: &BTreeMap<String, String>) {
    for (k, v) in profile_env {
        cmd.env(k, interpolate_env(v));
    }
}

async fn run_command_streaming(
    mut cmd: Command,
    ctx: &ToolContext,
    timeout: Duration,
    max_output_bytes: usize,
) -> Result<ToolOutput> {
    cmd.stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Ok(ToolOutput {
                content: format!("Failed to spawn process: {e}"),
                is_error: true,
            });
        }
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(64);
    if let Some(out) = stdout {
        let tx_out = tx.clone();
        tokio::spawn(async move {
            pump_stream(out, tx_out).await;
        });
    }
    if let Some(err) = stderr {
        let tx_err = tx.clone();
        tokio::spawn(async move {
            pump_stream(err, tx_err).await;
        });
    }
    drop(tx);

    let mut combined = String::new();
    let mut truncated = false;
    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);

    let mut timed_out = false;
    let mut cancelled = false;

    loop {
        tokio::select! {
            _ = ctx.cancel.cancelled() => {
                cancelled = true;
                let _ = child.kill().await;
                break;
            }
            _ = &mut deadline => {
                timed_out = true;
                let _ = child.kill().await;
                break;
            }
            maybe_chunk = rx.recv() => {
                match maybe_chunk {
                    Some(chunk) => {
                        ctx.emit_output(chunk.clone());
                        if combined.len() < max_output_bytes {
                            let remaining = max_output_bytes - combined.len();
                            if chunk.len() <= remaining {
                                combined.push_str(&chunk);
                            } else {
                                let slice: String = chunk.chars().take(remaining).collect();
                                combined.push_str(&slice);
                                truncated = true;
                            }
                        } else {
                            truncated = true;
                        }
                    }
                    None => break,
                }
            }
        }
    }

    let status = child.wait().await.ok();
    let exit_code = status.and_then(|s| s.code()).unwrap_or(-1);

    if truncated {
        combined.push_str(&format!(
            "\n[... output truncated at {max_output_bytes} bytes ...]"
        ));
    }
    if timed_out {
        combined.push_str(&format!(
            "\n[command timed out after {}s]",
            timeout.as_secs()
        ));
    }
    if cancelled {
        combined.push_str("\n[command cancelled]");
    }

    let summary = if combined.trim().is_empty() {
        format!("(exit code {exit_code}, no output)")
    } else {
        format!("{combined}\n\n[exit code: {exit_code}]")
    };

    Ok(ToolOutput {
        content: summary,
        is_error: timed_out || cancelled || exit_code != 0,
    })
}

async fn pump_stream<R: AsyncRead + Unpin>(mut reader: R, tx: tokio::sync::mpsc::Sender<String>) {
    let mut buf = [0u8; 4096];
    while let Ok(n) = reader.read(&mut buf).await {
        if n == 0 {
            break;
        }
        let text = String::from_utf8_lossy(&buf[..n]).into_owned();
        if tx.send(text).await.is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use tempfile::tempdir;
    use tokio_util::sync::CancellationToken;

    fn test_ctx(dir: &Path) -> ToolContext {
        ToolContext {
            profile_slug: "default".to_string(),
            workspace_dir: dir.to_path_buf(),
            session_id: None,
            run_id: None,
            cancel: CancellationToken::new(),
            on_output: None,
        }
    }

    #[tokio::test]
    async fn terminal_and_python_execute_successfully() {
        let dir = tempdir().unwrap();
        let ctx = test_ctx(dir.path());

        let term = TerminalTool::new(
            TerminalToolConfig::default(),
            BTreeMap::from([("ZHERMEX_TEST_VAR".to_string(), "42".to_string())]),
        );
        let res = term
            .execute(&ctx, json!({"command": "echo val=$ZHERMEX_TEST_VAR"}))
            .await
            .unwrap();
        assert!(!res.is_error);
        assert!(res.content.contains("val=42"));

        let py = ExecuteCodeTool::new(ExecuteCodeToolConfig::default(), 65_536, BTreeMap::new());
        let py_res = py
            .execute(&ctx, json!({"code": "print(6 * 7)"}))
            .await
            .unwrap();
        assert!(!py_res.is_error);
        assert!(py_res.content.contains("42"));
    }
}
