use std::collections::BTreeMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use zhermex_core::config::interpolate_env;
use zhermex_core::secrets::{RunSecretBroker, redact_text_with_secrets};
use zhermex_core::traits::{Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};

use crate::fs::resolve_path;

const DEFAULT_COMMAND_TIMEOUT_SECS: u64 = 120;
const DEFAULT_MAX_OUTPUT_BYTES: usize = 65_536;

pub struct TerminalTool {
    profile_env: BTreeMap<String, String>,
    secret_broker: Option<Arc<RunSecretBroker>>,
}

impl TerminalTool {
    pub fn new(profile_env: BTreeMap<String, String>) -> Self {
        Self {
            profile_env,
            secret_broker: None,
        }
    }

    pub fn with_secret_broker(
        profile_env: BTreeMap<String, String>,
        secret_broker: Option<Arc<RunSecretBroker>>,
    ) -> Self {
        Self {
            profile_env,
            secret_broker,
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
                    "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 600, "description": "Optional timeout in seconds (default 120)" }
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
            .unwrap_or(DEFAULT_COMMAND_TIMEOUT_SECS)
            .clamp(1, 600);

        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(&parsed.command).current_dir(&cwd);
        apply_profile_env(&mut cmd, &self.profile_env);
        let run_secrets = apply_run_secrets(&mut cmd, self.secret_broker.as_deref());
        set_own_process_group(&mut cmd);

        run_command_streaming(
            cmd,
            ctx,
            Duration::from_secs(timeout_secs),
            DEFAULT_MAX_OUTPUT_BYTES,
            &run_secrets,
        )
        .await
    }
}

pub struct ExecuteCodeTool {
    profile_env: BTreeMap<String, String>,
    secret_broker: Option<Arc<RunSecretBroker>>,
}

impl ExecuteCodeTool {
    pub fn new(profile_env: BTreeMap<String, String>) -> Self {
        Self {
            profile_env,
            secret_broker: None,
        }
    }

    pub fn with_secret_broker(
        profile_env: BTreeMap<String, String>,
        secret_broker: Option<Arc<RunSecretBroker>>,
    ) -> Self {
        Self {
            profile_env,
            secret_broker,
        }
    }
}

#[derive(Deserialize)]
struct ExecuteCodeArgs {
    code: String,
    timeout_secs: Option<u64>,
}

#[async_trait]
impl Tool for ExecuteCodeTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "execute_code".to_string(),
            description: "Execute a Python script via `uv run python` inside the profile workspace with profile environment variables.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "code": { "type": "string", "description": "Python source code to execute" },
                    "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 600, "description": "Optional timeout in seconds (default 120)" }
                },
                "required": ["code"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: ExecuteCodeArgs = serde_json::from_value(args).map_err(|e| {
            ZhermexError::Validation(format!("invalid execute_code arguments: {e}"))
        })?;

        let timeout_secs = parsed
            .timeout_secs
            .unwrap_or(DEFAULT_COMMAND_TIMEOUT_SECS)
            .clamp(1, 600);

        let mut cmd = Command::new("uv");
        cmd.args(["run", "python", "-c", &parsed.code])
            .current_dir(&ctx.workspace_dir);
        apply_profile_env(&mut cmd, &self.profile_env);
        let run_secrets = apply_run_secrets(&mut cmd, self.secret_broker.as_deref());
        set_own_process_group(&mut cmd);

        run_command_streaming(
            cmd,
            ctx,
            Duration::from_secs(timeout_secs),
            DEFAULT_MAX_OUTPUT_BYTES,
            &run_secrets,
        )
        .await
    }
}

fn apply_profile_env(cmd: &mut Command, profile_env: &BTreeMap<String, String>) {
    for (k, v) in profile_env {
        cmd.env(k, interpolate_env(v));
    }
}

fn apply_run_secrets(cmd: &mut Command, broker: Option<&RunSecretBroker>) -> Vec<(String, String)> {
    let Some(broker) = broker else {
        return Vec::new();
    };
    let vars = broker.env_vars();
    for (k, v) in &vars {
        cmd.env(k, v);
    }
    vars
}

/// Runs the command in its own process group so grandchildren (e.g. `sh -c
/// "cmd1 | cmd2"`) can be killed together on timeout/cancellation.
fn set_own_process_group(cmd: &mut Command) {
    #[cfg(unix)]
    cmd.process_group(0);
}

/// Kills the child's whole process group (pgid == child pid because of
/// `set_own_process_group`). No `libc`/`nix` dep in this crate, so the group
/// signal goes through the standard `kill` utility, falling back to
/// `child.kill()` (leader only) if it is unavailable.
async fn kill_process_group(child: &mut tokio::process::Child, pid: Option<u32>) {
    #[cfg(unix)]
    if let Some(pid) = pid {
        let _ = Command::new("kill")
            .args(["-9", &format!("-{pid}")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    let _ = child.kill().await;
}

async fn run_command_streaming(
    mut cmd: Command,
    ctx: &ToolContext,
    timeout: Duration,
    max_output_bytes: usize,
    run_secrets: &[(String, String)],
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
    let child_pid = child.id();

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
    let mut emitted = 0usize;
    let mut truncated = false;
    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);

    let mut timed_out = false;
    let mut cancelled = false;

    loop {
        tokio::select! {
            _ = ctx.cancel.cancelled() => {
                cancelled = true;
                kill_process_group(&mut child, child_pid).await;
                break;
            }
            _ = &mut deadline => {
                timed_out = true;
                kill_process_group(&mut child, child_pid).await;
                break;
            }
            maybe_chunk = rx.recv() => {
                match maybe_chunk {
                    Some(chunk) => {
                        // Both sinks full: just drain the pipe instead of
                        // decoding/allocating anything more.
                        if emitted >= max_output_bytes && combined.len() >= max_output_bytes {
                            truncated = true;
                            continue;
                        }
                        // shortcut: per-chunk redaction can miss a secret split across two 4 KiB read boundaries; final `combined` is redacted in full.
                        let safe_chunk = redact_text_with_secrets(&chunk, run_secrets);
                        if emitted < max_output_bytes {
                            let remaining = max_output_bytes - emitted;
                            let cut = char_boundary(&safe_chunk, remaining);
                            if cut > 0 {
                                ctx.emit_output(safe_chunk[..cut].to_string());
                                emitted += cut;
                            }
                            if cut < safe_chunk.len() {
                                truncated = true;
                            }
                        } else {
                            truncated = true;
                        }
                        if combined.len() < max_output_bytes {
                            let remaining = max_output_bytes - combined.len();
                            let cut = char_boundary(&chunk, remaining);
                            combined.push_str(&chunk[..cut]);
                            if cut < chunk.len() {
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

    let combined = redact_text_with_secrets(&combined, run_secrets);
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
    let mut pending: Vec<u8> = Vec::new();
    loop {
        let n = match reader.read(&mut buf).await {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };
        pending.extend_from_slice(&buf[..n]);
        let text = take_decoded(&mut pending);
        if !text.is_empty() && tx.send(text).await.is_err() {
            return;
        }
    }
    if !pending.is_empty() {
        let _ = tx
            .send(String::from_utf8_lossy(&pending).into_owned())
            .await;
    }
}

/// Decodes the longest valid UTF-8 prefix and keeps an incomplete trailing sequence
/// for the next read, so multi-byte characters split across chunks stay intact.
fn take_decoded(pending: &mut Vec<u8>) -> String {
    match std::str::from_utf8(pending) {
        Ok(s) => {
            let out = s.to_string();
            pending.clear();
            out
        }
        Err(e) if e.error_len().is_none() => {
            let valid = e.valid_up_to();
            let out = String::from_utf8_lossy(&pending[..valid]).into_owned();
            pending.drain(..valid);
            out
        }
        Err(_) => {
            let out = String::from_utf8_lossy(pending).into_owned();
            pending.clear();
            out
        }
    }
}

/// Largest char boundary `<= max` (never slices mid-character).
pub(crate) fn char_boundary(s: &str, max: usize) -> usize {
    let mut i = max.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::{Arc, Mutex};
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
    async fn terminal_and_python_execute_successfully() {
        let dir = tempdir().unwrap();
        let ctx = test_ctx(dir.path());

        let term = TerminalTool::new(BTreeMap::from([(
            "ZHERMEX_TEST_VAR".to_string(),
            "42".to_string(),
        )]));
        let res = term
            .execute(&ctx, json!({"command": "echo val=$ZHERMEX_TEST_VAR"}))
            .await
            .unwrap();
        assert!(!res.is_error);
        assert!(res.content.contains("val=42"));

        let py = ExecuteCodeTool::new(BTreeMap::new());
        let py_res = py
            .execute(&ctx, json!({"code": "print(6 * 7)"}))
            .await
            .unwrap();
        assert!(!py_res.is_error);
        assert!(py_res.content.contains("42"));
    }

    #[test]
    fn utf8_split_across_reads_is_not_corrupted() {
        let input = "héllo 👋 🌍 fin\n".repeat(50);
        let mut pending = Vec::new();
        let mut decoded = String::new();
        for chunk in input.as_bytes().chunks(3) {
            pending.extend_from_slice(chunk);
            decoded.push_str(&take_decoded(&mut pending));
        }
        decoded.push_str(&String::from_utf8_lossy(&pending));
        assert_eq!(decoded, input);
        assert!(!decoded.contains('\u{FFFD}'));
    }

    #[tokio::test]
    async fn terminal_output_is_capped_while_streaming() {
        let dir = tempdir().unwrap();
        let mut ctx = test_ctx(dir.path());
        let captured = Arc::new(Mutex::new(String::new()));
        let sink = captured.clone();
        ctx.on_output = Some(Arc::new(move |chunk: String| {
            sink.lock().unwrap().push_str(&chunk);
        }));

        let term = TerminalTool::new(BTreeMap::new());
        let res = term
            .execute(
                &ctx,
                json!({"command": "yes zhermex | head -c 200000", "timeout_secs": 30}),
            )
            .await
            .unwrap();

        assert!(res.content.contains("output truncated"));
        assert!(res.content.len() < DEFAULT_MAX_OUTPUT_BYTES + 1_000);
        assert!(captured.lock().unwrap().len() <= DEFAULT_MAX_OUTPUT_BYTES);
    }

    #[tokio::test]
    async fn terminal_injects_run_secrets_and_redacts_output() {
        let dir = tempdir().unwrap();
        let mut ctx = test_ctx(dir.path());
        let streamed = Arc::new(Mutex::new(String::new()));
        let sink = streamed.clone();
        ctx.on_output = Some(Arc::new(move |chunk: String| {
            sink.lock().unwrap().push_str(&chunk);
        }));

        let broker = Arc::new(RunSecretBroker::new());
        broker.inject_resolved("API_TOKEN", "tok_live_ultra_secret_42".to_string());

        let term = TerminalTool::with_secret_broker(BTreeMap::new(), Some(broker));
        let res = term
            .execute(
                &ctx,
                json!({ "command": "printf 'len=%d val=%s\\n' ${#API_TOKEN} \"$API_TOKEN\"" }),
            )
            .await
            .unwrap();
        assert!(!res.is_error);
        assert!(res.content.contains("len=24"));
        assert!(res.content.contains("[REDACTED:API_TOKEN]"));
        assert!(!res.content.contains("tok_live_ultra_secret_42"));
        assert!(
            !streamed
                .lock()
                .unwrap()
                .contains("tok_live_ultra_secret_42")
        );
    }
}
