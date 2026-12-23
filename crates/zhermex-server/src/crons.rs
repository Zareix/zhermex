use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use tokio::process::Command;
use tokio::sync::RwLock;
use tracing::Instrument;
use zhermex_core::config::{ProfileConfig, UploadsConfig, interpolate_env};
use zhermex_core::profile::ProfileLayout;
use zhermex_core::traits::{ContentPart, MessageRole, Notification};
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::{CronNotifyPolicy, CronPayload, CronRecord, ProfileStore, compute_next_run};
use zhermex_tools::code::engine::RunCycleOptions;
use zhermex_tools::fs::resolve_path;
use zhermex_tools::notify::{NotifyTarget, send_notification_checked};
use zhermex_tools::skills::read_skill_detail;

use crate::runs::RunTraceContext;
use crate::state::AppState;

const SCHEDULER_TICK_SECS: u64 = 15;
const SCRIPT_TIMEOUT_SECS: u64 = 300;
const PREFLIGHT_TIMEOUT_SECS: u64 = 60;

#[derive(Default, Clone)]
pub struct CronEngine {
    active_crons: Arc<RwLock<HashSet<(String, String)>>>,
}

impl CronEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn is_running(&self, profile_slug: &str, cron_id: &str) -> bool {
        self.active_crons
            .read()
            .await
            .contains(&(profile_slug.to_string(), cron_id.to_string()))
    }

    pub async fn active_crons_count(&self, profile_slug: &str) -> usize {
        self.active_crons
            .read()
            .await
            .iter()
            .filter(|(p, _)| p == profile_slug)
            .count()
    }

    /// Spawns the background scheduler loop waking every 15s across all enabled profiles.
    pub fn spawn_scheduler(&self, state: AppState) {
        let engine = self.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(SCHEDULER_TICK_SECS));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                if let Err(err) = engine.tick_once(&state).await {
                    tracing::warn!(error = %err, "cron scheduler tick error");
                }
            }
        });
    }

    /// Scans all enabled profiles and fires any due crons once.
    pub async fn tick_once(&self, state: &AppState) -> Result<()> {
        let profiles = state.global_store.list_all_profiles()?;
        let now = Utc::now();
        let now_iso = now.to_rfc3339();

        for profile in profiles {
            if !profile.enabled {
                continue;
            }
            let Ok(store) = state.profile_store(&profile.slug).await else {
                continue;
            };
            let Ok(due) = store.list_due_crons(&now_iso) else {
                continue;
            };
            for cron in due {
                // Immediately advance next_run_at so slow crons don't double-fire on next tick.
                let next_iso = compute_next_run(&cron.schedule, &cron.timezone, now)
                    .ok()
                    .map(|dt| dt.to_rfc3339());
                let _ = store.set_cron_next_run(&cron.id, next_iso.as_deref());

                // Overlap skips are logged as `cron.skipped` inside spawn_execution.
                let _ = self
                    .spawn_execution(
                        state.clone(),
                        profile.slug.clone(),
                        cron,
                        false,
                        RunTraceContext::default(),
                    )
                    .await;
            }
        }
        Ok(())
    }

    /// Triggers an immediate detached run of a cron (e.g. from UI "Run now" or `cron_manage`).
    pub fn trigger_now(
        &self,
        state: AppState,
        profile_slug: String,
        cron_id: String,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send>> {
        self.trigger_now_traced(state, profile_slug, cron_id, RunTraceContext::default())
    }

    pub fn trigger_now_traced(
        &self,
        state: AppState,
        profile_slug: String,
        cron_id: String,
        trace: RunTraceContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send>> {
        let engine = self.clone();
        Box::pin(async move {
            let store = state.profile_store(&profile_slug).await?;
            let cron = store
                .get_cron(&cron_id)?
                .ok_or_else(|| ZhermexError::NotFound(format!("cron '{cron_id}' not found")))?;
            engine
                .spawn_execution(state, profile_slug, cron, true, trace)
                .await
        })
    }

    async fn spawn_execution(
        &self,
        state: AppState,
        profile_slug: String,
        cron: CronRecord,
        is_manual: bool,
        trace: RunTraceContext,
    ) -> Result<()> {
        let key = (profile_slug.clone(), cron.id.clone());
        {
            let mut active = self.active_crons.write().await;
            if active.contains(&key) {
                let req_id = trace.request_id.as_deref().unwrap_or("");
                let user_id = trace.user_id.as_deref().unwrap_or("");
                tracing::info!(
                    event = "cron.skipped",
                    request_id = %req_id,
                    profile = %profile_slug,
                    user_id = %user_id,
                    source = "cron",
                    cron_id = %cron.id,
                    cron_name = %cron.name,
                    kind = %cron.kind.as_str(),
                    is_manual,
                    reason = "overlap",
                    "cron.skipped"
                );
                return Err(ZhermexError::Conflict(format!(
                    "cron '{}' is already running",
                    cron.name
                )));
            }
            active.insert(key.clone());
        }

        let engine = self.clone();
        let cron_span = tracing::info_span!(
            "cron.run",
            otel.name = "cron.run",
            request_id = trace.request_id.as_deref().unwrap_or(""),
            cron_id = %cron.id,
            cron_name = %cron.name,
            "cron.kind" = %cron.kind.as_str(),
            profile = %profile_slug,
            is_manual,
            status = tracing::field::Empty,
            duration_ms = tracing::field::Empty,
            exit_code = tracing::field::Empty,
        );
        let cron_span_inner = cron_span.clone();
        let fut: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> = Box::pin(
            async move {
                let started = Instant::now();
                let outcome = execute_cron(&state, &profile_slug, &cron, is_manual, &trace).await;
                let duration_ms = started.elapsed().as_millis() as u64;
                cron_span_inner.record("duration_ms", duration_ms);
                let req_id = trace.request_id.as_deref().unwrap_or("");
                let user_id = trace.user_id.as_deref().unwrap_or("");
                match outcome {
                    Ok(summary) if summary.status != "failed" => {
                        cron_span_inner.record("status", summary.status);
                        if let Some(code) = summary.exit_code {
                            cron_span_inner.record("exit_code", code);
                        }
                        tracing::info!(
                            event = "cron.completed",
                            request_id = %req_id,
                            profile = %profile_slug,
                            user_id = %user_id,
                            source = "cron",
                            cron_id = %cron.id,
                            cron_name = %cron.name,
                            kind = %cron.kind.as_str(),
                            is_manual,
                            status = %summary.status,
                            duration_ms,
                            exit_code = ?summary.exit_code,
                            "cron.completed"
                        );
                    }
                    Ok(summary) => {
                        cron_span_inner.record("status", summary.status);
                        if let Some(code) = summary.exit_code {
                            cron_span_inner.record("exit_code", code);
                        }
                        tracing::warn!(
                            event = "cron.failed",
                            request_id = %req_id,
                            profile = %profile_slug,
                            user_id = %user_id,
                            source = "cron",
                            cron_id = %cron.id,
                            cron_name = %cron.name,
                            kind = %cron.kind.as_str(),
                            is_manual,
                            error_class = "",
                            duration_ms,
                            exit_code = ?summary.exit_code,
                            error = "cron run finished with status 'failed'",
                            "cron.failed"
                        );
                    }
                    Err(err) => {
                        cron_span_inner.record("status", "failed");
                        tracing::warn!(
                            event = "cron.failed",
                            request_id = %req_id,
                            profile = %profile_slug,
                            user_id = %user_id,
                            source = "cron",
                            cron_id = %cron.id,
                            cron_name = %cron.name,
                            kind = %cron.kind.as_str(),
                            is_manual,
                            error_class = err.error_class(),
                            duration_ms,
                            exit_code = tracing::field::Empty,
                            error = %err,
                            "cron.failed"
                        );
                    }
                }
                engine.active_crons.write().await.remove(&key);
            }
            .instrument(cron_span),
        );
        tokio::spawn(fut);

        Ok(())
    }
}

struct CronOutcome {
    status: &'static str,
    exit_code: Option<i32>,
}

async fn execute_cron(
    state: &AppState,
    profile_slug: &str,
    cron: &CronRecord,
    is_manual: bool,
    trace: &RunTraceContext,
) -> Result<CronOutcome> {
    let req_id = trace.request_id.as_deref().unwrap_or("");
    let user_id = trace.user_id.as_deref().unwrap_or("");
    tracing::info!(
        event = "cron.started",
        request_id = %req_id,
        profile = %profile_slug,
        user_id = %user_id,
        source = "cron",
        cron_id = %cron.id,
        cron_name = %cron.name,
        kind = %cron.kind.as_str(),
        is_manual,
        "cron.started"
    );
    let store = state.profile_store(profile_slug).await?;
    let layout = state.home.profile(profile_slug)?;
    let raw_profile_cfg = ProfileConfig::load_or_create(&layout.config_path())?;
    let secret_provider =
        zhermex_tools::secrets::build_secret_provider(&raw_profile_cfg.tools.secrets, &store)
            .ok()
            .flatten();
    let profile_cfg = zhermex_tools::secrets::resolve_profile_config_secrets(
        secret_provider.as_deref(),
        &raw_profile_cfg,
    )
    .await;

    let cron_run = store.start_cron_run(&cron.id, None, None)?;
    let next_run_iso = if !is_manual && cron.enabled {
        compute_next_run(&cron.schedule, &cron.timezone, Utc::now())
            .ok()
            .map(|dt| dt.to_rfc3339())
    } else {
        None
    };

    match &cron.payload {
        CronPayload::Code {
            dry_run,
            no_cleanup,
            max_per_run,
        } => {
            let engine = match crate::code::build_server_code_engine(state, profile_slug).await {
                Ok(engine) => engine,
                Err(err) => {
                    let err_str = err.to_string();
                    let session_id = record_code_cron_session(&store, cron, true, &err_str)?;
                    store.finish_cron_run(
                        &cron_run.id,
                        &cron.id,
                        "failed",
                        None,
                        Some(&err_str),
                        session_id.as_deref(),
                        None,
                        next_run_iso.as_deref(),
                    )?;
                    maybe_notify_cron(
                        state,
                        profile_slug,
                        &profile_cfg,
                        cron,
                        trace,
                        "failed",
                        true,
                        &err_str,
                        session_id.as_deref(),
                    )
                    .await;
                    return Ok(CronOutcome {
                        status: "failed",
                        exit_code: None,
                    });
                }
            };

            let cycle_res = engine
                .run_cycle(RunCycleOptions {
                    dry_run: *dry_run,
                    no_cleanup: *no_cleanup,
                    max_per_run: *max_per_run,
                    ..Default::default()
                })
                .await;

            match cycle_res {
                Ok(report) => {
                    let any_succeeded = report.launched.iter().any(|o| o.status == "launched");
                    let has_failures = !report.repo_errors.is_empty()
                        || report.launched.iter().any(|o| o.status == "failed")
                        || report.cleanup.as_ref().is_some_and(|c| c.error_count > 0);
                    let status = if has_failures && !any_succeeded {
                        "failed"
                    } else {
                        "completed"
                    };
                    let is_error = status == "failed";
                    let trimmed_out = report.markdown.trim().to_string();
                    let session_id =
                        record_code_cron_session(&store, cron, is_error, &trimmed_out)?;
                    store.finish_cron_run(
                        &cron_run.id,
                        &cron.id,
                        status,
                        Some(if is_error { 1 } else { 0 }),
                        if trimmed_out.is_empty() {
                            None
                        } else {
                            Some(trimmed_out.as_str())
                        },
                        session_id.as_deref(),
                        None,
                        next_run_iso.as_deref(),
                    )?;
                    maybe_notify_cron(
                        state,
                        profile_slug,
                        &profile_cfg,
                        cron,
                        trace,
                        status,
                        is_error,
                        &trimmed_out,
                        session_id.as_deref(),
                    )
                    .await;
                    Ok(CronOutcome {
                        status,
                        exit_code: Some(if is_error { 1 } else { 0 }),
                    })
                }
                Err(err) => {
                    let err_str = err.to_string();
                    let session_id = record_code_cron_session(&store, cron, true, &err_str)?;
                    store.finish_cron_run(
                        &cron_run.id,
                        &cron.id,
                        "failed",
                        Some(1),
                        Some(&err_str),
                        session_id.as_deref(),
                        None,
                        next_run_iso.as_deref(),
                    )?;
                    maybe_notify_cron(
                        state,
                        profile_slug,
                        &profile_cfg,
                        cron,
                        trace,
                        "failed",
                        true,
                        &err_str,
                        session_id.as_deref(),
                    )
                    .await;
                    Ok(CronOutcome {
                        status: "failed",
                        exit_code: Some(1),
                    })
                }
            }
        }
        CronPayload::Script { command, cwd } => {
            let workdir = cwd
                .as_deref()
                .map(|c| resolve_path(&layout.workspace_dir(), c))
                .unwrap_or_else(|| layout.workspace_dir());

            let (exit_code, output, timed_out) = run_shell_command(
                command,
                &workdir,
                &profile_cfg.env,
                Duration::from_secs(SCRIPT_TIMEOUT_SECS),
            )
            .await;

            let is_error = timed_out || exit_code != Some(0);
            let status = if is_error { "failed" } else { "completed" };
            let trimmed_out = output.trim().to_string();

            let uploads_limits = state.config.read().await.uploads;
            let session_id = record_script_cron_session(
                &store,
                &layout,
                cron,
                command,
                exit_code,
                timed_out,
                is_error,
                &trimmed_out,
                &uploads_limits,
            )
            .await?;

            store.finish_cron_run(
                &cron_run.id,
                &cron.id,
                status,
                exit_code,
                if trimmed_out.is_empty() {
                    None
                } else {
                    Some(trimmed_out.as_str())
                },
                session_id.as_deref(),
                None,
                next_run_iso.as_deref(),
            )?;

            maybe_notify_cron(
                state,
                profile_slug,
                &profile_cfg,
                cron,
                trace,
                status,
                is_error,
                &trimmed_out,
                session_id.as_deref(),
            )
            .await;
            Ok(CronOutcome { status, exit_code })
        }
        CronPayload::Prompt {
            prompt,
            skills,
            preflight,
            model_override,
        } => {
            let mut prompt_sections = Vec::new();

            // Optional zero-token preflight check
            if let Some(pf_cmd) = preflight
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let (exit_code, pf_out, timed_out) = run_shell_command(
                    pf_cmd,
                    &layout.workspace_dir(),
                    &profile_cfg.env,
                    Duration::from_secs(PREFLIGHT_TIMEOUT_SECS),
                )
                .await;
                if timed_out || exit_code != Some(0) {
                    let excerpt = if pf_out.trim().is_empty() {
                        format!(
                            "Preflight skipped LLM run (exit {:?}{}).",
                            exit_code,
                            if timed_out { ", timed out" } else { "" }
                        )
                    } else {
                        pf_out.trim().to_string()
                    };
                    store.finish_cron_run(
                        &cron_run.id,
                        &cron.id,
                        "skipped",
                        exit_code,
                        Some(&excerpt),
                        None,
                        None,
                        next_run_iso.as_deref(),
                    )?;
                    tracing::info!(
                        event = "cron.skipped",
                        request_id = %req_id,
                        profile = %profile_slug,
                        user_id = %user_id,
                        source = "cron",
                        cron_id = %cron.id,
                        cron_name = %cron.name,
                        kind = %cron.kind.as_str(),
                        is_manual,
                        reason = "preflight",
                        exit_code = ?exit_code,
                        "cron.skipped"
                    );
                    return Ok(CronOutcome {
                        status: "skipped",
                        exit_code,
                    });
                }
                if !pf_out.trim().is_empty() {
                    prompt_sections.push(format!(
                        "<preflight_output>\n{}\n</preflight_output>",
                        pf_out.trim()
                    ));
                }
            }

            // Pre-loaded skills
            for slug in skills {
                if let Ok(detail) = read_skill_detail(&layout, slug) {
                    prompt_sections.push(format!(
                        "<preloaded_skill name=\"{}\">\n{}\n</preloaded_skill>",
                        detail.slug, detail.content
                    ));
                }
            }

            prompt_sections.push(prompt.clone());
            let full_prompt = prompt_sections.join("\n\n");

            let session = store.create_session_for_cron(
                &format!("[Cron] {}", cron.name),
                &cron.id,
                model_override.as_deref(),
            )?;

            let started = state
                .run_manager
                .start_cron_run_traced(
                    state.clone(),
                    profile_slug.to_string(),
                    session.id.clone(),
                    vec![ContentPart::Text { text: full_prompt }],
                    trace.clone(),
                )
                .await;

            let run = match started {
                Ok((run, _msg)) => run,
                Err(err) => {
                    let err_str = err.to_string();
                    store.finish_cron_run(
                        &cron_run.id,
                        &cron.id,
                        "failed",
                        None,
                        Some(&err_str),
                        Some(&session.id),
                        None,
                        next_run_iso.as_deref(),
                    )?;
                    maybe_notify_cron(
                        state,
                        profile_slug,
                        &profile_cfg,
                        cron,
                        trace,
                        "failed",
                        true,
                        &err_str,
                        Some(&session.id),
                    )
                    .await;
                    return Ok(CronOutcome {
                        status: "failed",
                        exit_code: None,
                    });
                }
            };

            // Wait for the detached agent run to finish
            loop {
                if !state
                    .run_manager
                    .is_session_running(profile_slug, &session.id)
                    .await
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }

            let final_run = store.get_run(&run.id)?;
            let run_status = final_run
                .as_ref()
                .map(|r| r.status.as_str())
                .unwrap_or("completed");
            let is_error = run_status == "failed" || run_status == "cancelled";
            let status = if is_error { "failed" } else { "completed" };

            let excerpt = if let Some(err) = final_run.as_ref().and_then(|r| r.error.clone()) {
                err
            } else {
                store
                    .list_messages(&session.id)?
                    .into_iter()
                    .rev()
                    .filter(|m| m.role == MessageRole::Assistant)
                    .find_map(|m| {
                        let txt: String = m
                            .parts
                            .iter()
                            .filter_map(|p| match p {
                                ContentPart::Text { text } => Some(text.as_str()),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        let trimmed = txt.trim();
                        if trimmed.is_empty() {
                            None
                        } else {
                            Some(trimmed.to_string())
                        }
                    })
                    .unwrap_or_default()
            };

            store.finish_cron_run(
                &cron_run.id,
                &cron.id,
                status,
                None,
                if excerpt.is_empty() {
                    None
                } else {
                    Some(excerpt.as_str())
                },
                Some(&session.id),
                Some(&run.id),
                next_run_iso.as_deref(),
            )?;

            maybe_notify_cron(
                state,
                profile_slug,
                &profile_cfg,
                cron,
                trace,
                status,
                is_error,
                &excerpt,
                Some(&session.id),
            )
            .await;
            Ok(CronOutcome {
                status,
                exit_code: None,
            })
        }
    }
}

/// Persists a simplified cron session for a native `CronKind::Code` run whenever
/// it produces markdown output or fails, keeping silent no-op polls out of sessions.
fn record_code_cron_session(
    store: &ProfileStore,
    cron: &CronRecord,
    is_error: bool,
    trimmed_out: &str,
) -> Result<Option<String>> {
    if trimmed_out.is_empty() && !is_error {
        return Ok(None);
    }

    let session =
        store.create_session_for_cron(&format!("[Cron] {}", cron.name), &cron.id, None)?;
    let user_prompt = format!("Cron code: {}", cron.name);
    store.insert_message(
        &session.id,
        None,
        MessageRole::User,
        &[ContentPart::Text { text: user_prompt }],
        None,
    )?;

    let body = if !trimmed_out.is_empty() {
        trimmed_out.to_string()
    } else {
        "Code orchestration cycle failed.".to_string()
    };
    store.insert_message(
        &session.id,
        None,
        MessageRole::Assistant,
        &[ContentPart::Text { text: body }],
        None,
    )?;

    Ok(Some(session.id))
}

/// Persists a cron session for a script run whenever it produces output or fails,
/// so script results appear in the session list, Cron simplified view, FTS5 search,
/// and notification deep links without spamming empty silent polls.
#[allow(clippy::too_many_arguments)]
async fn record_script_cron_session(
    store: &ProfileStore,
    layout: &ProfileLayout,
    cron: &CronRecord,
    command: &str,
    exit_code: Option<i32>,
    timed_out: bool,
    is_error: bool,
    trimmed_out: &str,
    uploads_limits: &UploadsConfig,
) -> Result<Option<String>> {
    if trimmed_out.is_empty() && !is_error {
        return Ok(None);
    }

    let session =
        store.create_session_for_cron(&format!("[Cron] {}", cron.name), &cron.id, None)?;

    let status_summary = if timed_out {
        format!("timed out after {SCRIPT_TIMEOUT_SECS}s")
    } else if let Some(code) = exit_code {
        format!("exit {code}")
    } else {
        "failed to spawn".to_string()
    };
    let user_prompt = format!("Cron script ({status_summary}):\n```sh\n{command}\n```");
    store.insert_message(
        &session.id,
        None,
        MessageRole::User,
        &[ContentPart::Text { text: user_prompt }],
        None,
    )?;

    let raw_reply = if !trimmed_out.is_empty() {
        trimmed_out.to_string()
    } else {
        format!("Script failed ({status_summary}).")
    };
    let extracted = crate::attachments::extract_assistant_media_directives(
        store,
        layout,
        &session.id,
        &raw_reply,
        uploads_limits,
    )
    .await;

    let mut assistant_parts = Vec::new();
    if !extracted.cleaned_text.is_empty() {
        assistant_parts.push(ContentPart::Text {
            text: extracted.cleaned_text,
        });
    }
    assistant_parts.extend(extracted.attachments);
    if assistant_parts.is_empty() {
        assistant_parts.push(ContentPart::Text { text: raw_reply });
    }

    let committed = store.insert_message(
        &session.id,
        None,
        MessageRole::Assistant,
        &assistant_parts,
        None,
    )?;
    if !extracted.attachment_ids.is_empty() {
        store.link_attachments_to_message(&extracted.attachment_ids, &session.id, &committed.id)?;
    }

    Ok(Some(session.id))
}

async fn run_shell_command(
    command: &str,
    cwd: &Path,
    profile_env: &BTreeMap<String, String>,
    timeout: Duration,
) -> (Option<i32>, String, bool) {
    let mut cmd = Command::new("sh");
    cmd.arg("-c")
        .arg(command)
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (k, v) in profile_env {
        cmd.env(k, interpolate_env(v));
    }

    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (None, format!("failed to spawn command: {e}"), false),
    };

    match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(Ok(output)) => {
            let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
            let err_str = String::from_utf8_lossy(&output.stderr);
            if !err_str.is_empty() {
                if !combined.is_empty() && !combined.ends_with('\n') {
                    combined.push('\n');
                }
                combined.push_str(&err_str);
            }
            (output.status.code(), combined, false)
        }
        Ok(Err(e)) => (None, format!("command I/O error: {e}"), false),
        Err(_) => (
            None,
            format!("command timed out after {}s", timeout.as_secs()),
            true,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
async fn maybe_notify_cron(
    state: &AppState,
    profile_slug: &str,
    profile_cfg: &ProfileConfig,
    cron: &CronRecord,
    trace: &RunTraceContext,
    status: &str,
    is_error: bool,
    output: &str,
    session_id: Option<&str>,
) {
    let should_send = match cron.notify_policy {
        CronNotifyPolicy::Never => false,
        CronNotifyPolicy::OnError => is_error,
        CronNotifyPolicy::OnOutput => is_error || !output.trim().is_empty(),
        CronNotifyPolicy::Always => true,
    } || (is_error && profile_cfg.notifications.on_cron_failure);

    if !should_send {
        return;
    }

    let notifier_name = cron
        .notifier_name
        .as_deref()
        .or(profile_cfg.notifications.default_notifier.as_deref());

    let (notifier_cfg, server_cfg) = {
        let global = state.config.read().await;
        let n = if let Some(name) = notifier_name {
            global.notifiers.get(name).cloned()
        } else {
            global.notifiers.values().next().cloned()
        };
        (n, global.server.clone())
    };

    let Some(cfg) = notifier_cfg else {
        return;
    };

    let default_title = if is_error {
        format!("Cron failed: {}", cron.name)
    } else {
        format!("Cron {status}: {}", cron.name)
    };
    let (title, body) = if output.trim().is_empty() {
        (
            default_title,
            format!("Cron '{}' finished with status '{status}'.", cron.name),
        )
    } else {
        format_cron_notification(default_title, output)
    };

    let group = resolve_cron_notify_group(cron.notify_group.as_deref());
    let url = session_id.and_then(|sid| cfg.build_session_url(&server_cfg, sid, profile_slug));
    let session_id_log = session_id.unwrap_or("");
    let req_id = trace.request_id.as_deref().unwrap_or("");
    let user_id = trace.user_id.as_deref().unwrap_or("");
    let started = Instant::now();
    let target = NotifyTarget {
        global_store: &state.global_store,
        user_id: trace.user_id.as_deref(),
        profile_slug,
    };
    match send_notification_checked(
        &cfg,
        Notification {
            title,
            body,
            url,
            group: Some(group),
        },
        Some(&target),
    )
    .await
    {
        Ok((notifier_kind, notif_status)) => {
            tracing::info!(
                event = "notification.sent",
                request_id = %req_id,
                profile = %profile_slug,
                user_id = %user_id,
                source = "cron",
                cron_id = %cron.id,
                session_id = %session_id_log,
                run_id = "",
                notifier_kind = %notifier_kind,
                trigger = "cron",
                status = notif_status,
                duration_ms = started.elapsed().as_millis() as u64,
                "notification.sent"
            );
        }
        Err(err) => {
            tracing::warn!(
                event = "notification.failed",
                request_id = %req_id,
                profile = %profile_slug,
                user_id = %user_id,
                source = "cron",
                cron_id = %cron.id,
                session_id = %session_id_log,
                run_id = "",
                trigger = "cron",
                error_class = err.error_class(),
                duration_ms = started.elapsed().as_millis() as u64,
                error = %err,
                "notification.failed"
            );
        }
    }
}

/// Default notification group used when a cron has no explicit `notify_group`.
const DEFAULT_CRON_NOTIFY_GROUP: &str = "Zhermex Crons";

/// Bark caps notification group names at 80 characters.
const MAX_NOTIFY_GROUP_CHARS: usize = 80;

fn resolve_cron_notify_group(notify_group: Option<&str>) -> String {
    let raw = notify_group
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_CRON_NOTIFY_GROUP);
    raw.chars().take(MAX_NOTIFY_GROUP_CHARS).collect()
}

/// Maximum body size (in UTF-8 bytes) we send to a push notifier.
///
/// APNs caps a whole payload at 4 KB once JSON-escaped, so stay well below it.
const MAX_NOTIFY_BODY_BYTES: usize = 3200;

/// Returns the text of a markdown heading line (`#` to `######`), if any.
fn heading_text(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let text = trimmed[hashes..].strip_prefix(' ')?.trim();
    (!text.is_empty()).then_some(text)
}

/// Prepares a cron's raw output for a push notification.
///
/// A leading markdown heading (`# …` to `###### …`) becomes the notification
/// title and is removed from the body, which lets scripts control their own
/// title. The body is kept as markdown (Bark renders it) and clipped on a line
/// boundary so it fits in a push payload instead of being cut mid-word.
fn format_cron_notification(default_title: String, output: &str) -> (String, String) {
    let trimmed = output.trim();
    let mut title = default_title;
    let mut body = trimmed;

    if let Some(first_line) = trimmed.lines().next()
        && let Some(heading) = heading_text(first_line)
    {
        title = heading.to_string();
        body = trimmed[first_line.len()..].trim_start();
    }

    (title, clip_notification_body(body))
}

fn clip_notification_body(body: &str) -> String {
    if body.len() <= MAX_NOTIFY_BODY_BYTES {
        return body.to_string();
    }

    let mut cut = MAX_NOTIFY_BODY_BYTES;
    while cut > 0 && !body.is_char_boundary(cut) {
        cut -= 1;
    }

    let slice = &body[..cut];
    let end = slice.rfind('\n').unwrap_or(cut);
    let mut clipped = body[..end].trim_end().to_string();
    if clipped.is_empty() {
        clipped = slice.trim_end().to_string();
    }
    clipped.push('…');
    clipped
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_CRON_NOTIFY_GROUP, MAX_NOTIFY_BODY_BYTES, MAX_NOTIFY_GROUP_CHARS,
        format_cron_notification, resolve_cron_notify_group,
    };

    #[test]
    fn resolve_notify_group_defaults_trims_and_caps_length() {
        assert_eq!(resolve_cron_notify_group(None), DEFAULT_CRON_NOTIFY_GROUP);
        assert_eq!(
            resolve_cron_notify_group(Some("   ")),
            DEFAULT_CRON_NOTIFY_GROUP
        );
        assert_eq!(resolve_cron_notify_group(Some("  Deals  ")), "Deals");
        let long = "é".repeat(120);
        let resolved = resolve_cron_notify_group(Some(&long));
        assert_eq!(resolved.chars().count(), MAX_NOTIFY_GROUP_CHARS);
    }

    #[test]
    fn heading_becomes_title_and_is_stripped_from_body() {
        let (title, body) = format_cron_notification(
            "Cron completed".to_string(),
            "# Dealabs Top 10 — 02/12/2026\n\n1. Foo\n2. Bar\n",
        );
        assert_eq!(title, "Dealabs Top 10 — 02/12/2026");
        assert_eq!(body, "1. Foo\n2. Bar");
    }

    #[test]
    fn level_two_heading_becomes_title() {
        let (title, body) = format_cron_notification(
            "Cron completed".to_string(),
            "## Dealabs Top 10 — 02/12/2026\n\n### 1. Foo\n**9.99€** • Bar\n🔗 [Lien](https://example.com)",
        );
        assert_eq!(title, "Dealabs Top 10 — 02/12/2026");
        assert!(body.starts_with("### 1. Foo"));
        assert!(body.contains("[Lien](https://example.com)"));
    }

    #[test]
    fn without_heading_the_default_title_is_kept() {
        let (title, body) = format_cron_notification("Cron completed".to_string(), "all good");
        assert_eq!(title, "Cron completed");
        assert_eq!(body, "all good");
    }

    #[test]
    fn blank_heading_is_not_used_as_title() {
        let (title, body) = format_cron_notification("Cron completed".to_string(), "#   \nbody");
        assert_eq!(title, "Cron completed");
        assert_eq!(body, "#   \nbody");
    }

    #[test]
    fn long_output_is_clipped_on_a_line_boundary() {
        let line = "ligne de notification assez longue\n";
        let output = line.repeat(200);
        let (_, body) = format_cron_notification("t".to_string(), &output);
        assert!(body.len() <= MAX_NOTIFY_BODY_BYTES + '…'.len_utf8());
        assert!(body.ends_with('…'));
        assert!(body.trim_end_matches('…').ends_with("longue"));
    }

    #[test]
    fn clipping_respects_char_boundaries() {
        let output = "é".repeat(MAX_NOTIFY_BODY_BYTES);
        let (_, body) = format_cron_notification("t".to_string(), &output);
        assert!(body.ends_with('…'));
        assert!(body.len() <= MAX_NOTIFY_BODY_BYTES + '…'.len_utf8());
    }

    #[tokio::test]
    async fn script_cron_creates_session_on_output_or_error_and_skips_silent_ok() {
        use zhermex_core::config::UploadsConfig;
        use zhermex_core::profile::HomeLayout;
        use zhermex_core::traits::{ContentPart, MessageRole};
        use zhermex_storage::{CreateCronInput, CronNotifyPolicy, CronPayload, ProfileStore};

        let tmp = tempfile::tempdir().unwrap();
        let home = HomeLayout::resolve(Some(tmp.path().to_path_buf())).unwrap();
        let layout = home.profile("default").unwrap();
        layout.ensure_initialized().unwrap();
        let store = ProfileStore::open(&layout.state_db_path()).unwrap();

        let cron = store
            .create_cron(CreateCronInput {
                name: "Dealabs Top 10".to_string(),
                enabled: true,
                schedule: "0 18 * * *".to_string(),
                timezone: "Europe/Paris".to_string(),
                payload: CronPayload::Script {
                    command: "echo hi".to_string(),
                    cwd: None,
                },
                notify_policy: CronNotifyPolicy::OnOutput,
                notifier_name: None,
                notify_group: None,
                hide_from_sessions: false,
            })
            .unwrap();

        let limits = UploadsConfig::default();

        // Silent zero-output success creates no session.
        let silent = super::record_script_cron_session(
            &store,
            &layout,
            &cron,
            "echo",
            Some(0),
            false,
            false,
            "",
            &limits,
        )
        .await
        .unwrap();
        assert!(silent.is_none());

        // Non-empty output creates a cron session with user command + assistant output.
        let with_out = super::record_script_cron_session(
            &store,
            &layout,
            &cron,
            "dealabs-top10.py",
            Some(0),
            false,
            false,
            "## Dealabs Top 10\n\n**153.43€**",
            &limits,
        )
        .await
        .unwrap()
        .expect("session created");
        let session = store.get_session(&with_out).unwrap().unwrap();
        assert_eq!(session.source, "cron");
        assert_eq!(session.cron_id.as_deref(), Some(cron.id.as_str()));
        assert_eq!(session.title, "[Cron] Dealabs Top 10");

        let msgs = store.list_messages(&with_out).unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].role, MessageRole::User);
        assert_eq!(msgs[1].role, MessageRole::Assistant);
        assert!(matches!(
            msgs[1].parts.first(),
            Some(ContentPart::Text { text }) if text.contains("Dealabs Top 10")
        ));

        // Failed run with empty stdout still creates a session describing the failure.
        let failed = super::record_script_cron_session(
            &store,
            &layout,
            &cron,
            "false",
            Some(1),
            false,
            true,
            "",
            &limits,
        )
        .await
        .unwrap()
        .expect("failed session created");
        let failed_msgs = store.list_messages(&failed).unwrap();
        assert_eq!(failed_msgs.len(), 2);
        assert!(matches!(
            failed_msgs[1].parts.first(),
            Some(ContentPart::Text { text }) if text.contains("exit 1")
        ));
    }
}
