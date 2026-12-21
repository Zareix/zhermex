use std::collections::BTreeMap;

use chrono::DateTime;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use zhermex_core::config::ModelPricing;
use zhermex_core::traits::TokenUsage;
use zhermex_core::{Result, ZhermexError};

use crate::state::ProfileStore;

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct UsageTotals {
    pub runs_total: i64,
    pub runs_completed: i64,
    pub runs_failed: i64,
    pub runs_cancelled: i64,
    pub turns_total: i64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    #[serde(default)]
    pub cached_tokens: u64,
    #[serde(default)]
    pub cache_read_input_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
    #[serde(default)]
    pub cache_hit_rate: Option<f64>,
    pub avg_ttft_ms: Option<f64>,
    pub avg_duration_ms: Option<f64>,
    pub estimated_cost_usd: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct SourceBucket {
    pub runs: i64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    #[serde(default)]
    pub cached_tokens: u64,
    #[serde(default)]
    pub cache_read_input_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
    #[serde(default)]
    pub cache_hit_rate: Option<f64>,
    pub estimated_cost_usd: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct SourceSplitStats {
    pub chat: SourceBucket,
    pub cron: SourceBucket,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DailyUsagePoint {
    pub date: String,
    pub runs: i64,
    pub chat_runs: i64,
    pub cron_runs: i64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    #[serde(default)]
    pub cached_tokens: u64,
    #[serde(default)]
    pub cache_read_input_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
    #[serde(default)]
    pub cache_hit_rate: Option<f64>,
    pub estimated_cost_usd: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ModelUsageStat {
    pub model: String,
    pub runs: i64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    #[serde(default)]
    pub cached_tokens: u64,
    #[serde(default)]
    pub cache_read_input_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
    #[serde(default)]
    pub cache_hit_rate: Option<f64>,
    pub avg_ttft_ms: Option<f64>,
    pub avg_duration_ms: Option<f64>,
    pub estimated_cost_usd: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ToolUsageStat {
    pub tool_name: String,
    pub mcp_server: Option<String>,
    pub calls: i64,
    pub errors: i64,
    pub error_rate: f64,
    pub avg_duration_ms: f64,
    pub max_duration_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct McpServerUsageStat {
    pub server: String,
    pub calls: i64,
    pub errors: i64,
    pub error_rate: f64,
    pub avg_duration_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UsageStatsReport {
    pub from: String,
    pub to: String,
    pub totals: UsageTotals,
    pub by_source: SourceSplitStats,
    pub daily: Vec<DailyUsagePoint>,
    pub by_model: Vec<ModelUsageStat>,
    pub tools: Vec<ToolUsageStat>,
    pub mcp_servers: Vec<McpServerUsageStat>,
}

#[derive(Default)]
struct DailyAcc {
    runs: i64,
    chat_runs: i64,
    cron_runs: i64,
    prompt_tokens: u64,
    completion_tokens: u64,
    total_tokens: u64,
    cached_tokens: u64,
    cache_read_input_tokens: u64,
    cache_creation_input_tokens: u64,
    cache_read_norm: u64,
    cost_usd: f64,
    has_cost: bool,
}

#[derive(Default)]
struct ModelAcc {
    runs: i64,
    prompt_tokens: u64,
    completion_tokens: u64,
    total_tokens: u64,
    cached_tokens: u64,
    cache_read_input_tokens: u64,
    cache_creation_input_tokens: u64,
    cache_read_norm: u64,
    ttft_sum: i64,
    ttft_count: i64,
    duration_sum: i64,
    duration_count: i64,
    cost_usd: f64,
    has_cost: bool,
}

fn cache_hit_rate(cache_read: u64, prompt_tokens: u64) -> Option<f64> {
    (prompt_tokens > 0).then(|| round_4(cache_read as f64 / prompt_tokens as f64))
}

fn lookup_model_pricing<'a>(
    model: &str,
    pricing: &'a BTreeMap<String, ModelPricing>,
) -> Option<&'a ModelPricing> {
    if let Some(exact) = pricing.get(model) {
        return Some(exact);
    }
    let normalized = model.trim();
    if let Some((_, short)) = normalized.rsplit_once('/')
        && let Some(p) = pricing.get(short)
    {
        return Some(p);
    }
    None
}

fn parse_duration_ms(started_at: &str, finished_at: Option<&str>) -> Option<i64> {
    let fin = finished_at?;
    let start_dt = DateTime::parse_from_rfc3339(started_at).ok()?;
    let end_dt = DateTime::parse_from_rfc3339(fin).ok()?;
    let ms = (end_dt - start_dt).num_milliseconds();
    (ms >= 0).then_some(ms)
}

fn round_1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round_4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

fn round_6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

impl ProfileStore {
    pub fn query_usage_stats(
        &self,
        from_iso: &str,
        to_iso: &str,
        pricing: &BTreeMap<String, ModelPricing>,
    ) -> Result<UsageStatsReport> {
        let conn = self.conn.lock().expect("state db mutex poisoned");

        let mut totals = UsageTotals::default();
        let mut by_source = SourceSplitStats::default();
        let mut chat_has_cost = false;
        let mut cron_has_cost = false;
        let mut total_has_cost = false;
        let mut total_cost_usd = 0.0_f64;
        let mut chat_cost_usd = 0.0_f64;
        let mut cron_cost_usd = 0.0_f64;
        let mut total_cache_read_norm = 0_u64;
        let mut chat_cache_read_norm = 0_u64;
        let mut cron_cache_read_norm = 0_u64;

        let mut total_ttft_sum = 0_i64;
        let mut total_ttft_count = 0_i64;
        let mut total_dur_sum = 0_i64;
        let mut total_dur_count = 0_i64;

        let mut daily_map: BTreeMap<String, DailyAcc> = BTreeMap::new();
        let mut model_map: BTreeMap<String, ModelAcc> = BTreeMap::new();

        {
            let mut stmt = conn
                .prepare(
                    "SELECT r.status, r.started_at, r.finished_at, r.model_used, r.usage_json,
                            r.ttft_ms, r.turns_count, COALESCE(s.source, 'chat'), r.duration_ms
                     FROM runs r
                     LEFT JOIN sessions s ON s.id = r.session_id
                     WHERE r.started_at >= ?1 AND r.started_at <= ?2
                     ORDER BY r.started_at ASC",
                )
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;

            let rows = stmt
                .query_map(params![from_iso, to_iso], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, Option<i64>>(5)?,
                        row.get::<_, i64>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, Option<i64>>(8)?,
                    ))
                })
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;

            for row in rows {
                let (
                    status,
                    started_at,
                    finished_at,
                    model_used,
                    usage_json,
                    ttft_ms,
                    turns_count,
                    source,
                    stored_duration_ms,
                ) = row.map_err(|e| ZhermexError::Storage(e.to_string()))?;

                totals.runs_total += 1;
                match status.as_str() {
                    "completed" => totals.runs_completed += 1,
                    "failed" => totals.runs_failed += 1,
                    "cancelled" => totals.runs_cancelled += 1,
                    _ => {}
                }
                totals.turns_total += turns_count;

                let usage: TokenUsage = usage_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or_default();
                let effective_total = if usage.total_tokens > 0 {
                    usage.total_tokens
                } else {
                    usage.prompt_tokens + usage.completion_tokens
                };

                totals.prompt_tokens += usage.prompt_tokens;
                totals.completion_tokens += usage.completion_tokens;
                totals.total_tokens += effective_total;
                let run_cache_read = usage.cache_read_tokens();
                totals.cached_tokens += usage.cached_tokens;
                totals.cache_read_input_tokens += usage.cache_read_input_tokens;
                totals.cache_creation_input_tokens += usage.cache_creation_input_tokens;
                total_cache_read_norm += run_cache_read;

                if let Some(ttft) = ttft_ms
                    && ttft >= 0
                {
                    total_ttft_sum += ttft;
                    total_ttft_count += 1;
                }

                let duration_ms = stored_duration_ms
                    .filter(|d| *d >= 0)
                    .or_else(|| parse_duration_ms(&started_at, finished_at.as_deref()));
                if let Some(dur) = duration_ms {
                    total_dur_sum += dur;
                    total_dur_count += 1;
                }

                let model_name = model_used
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("unknown")
                    .to_string();

                let run_cost = lookup_model_pricing(&model_name, pricing)
                    .map(|p| p.estimate_cost_usd(usage.prompt_tokens, usage.completion_tokens));

                if let Some(cost) = run_cost {
                    total_has_cost = true;
                    total_cost_usd += cost;
                }

                let is_cron = source == "cron";
                if is_cron {
                    by_source.cron.runs += 1;
                    by_source.cron.prompt_tokens += usage.prompt_tokens;
                    by_source.cron.completion_tokens += usage.completion_tokens;
                    by_source.cron.total_tokens += effective_total;
                    by_source.cron.cached_tokens += usage.cached_tokens;
                    by_source.cron.cache_read_input_tokens += usage.cache_read_input_tokens;
                    by_source.cron.cache_creation_input_tokens += usage.cache_creation_input_tokens;
                    cron_cache_read_norm += run_cache_read;
                    if let Some(cost) = run_cost {
                        cron_has_cost = true;
                        cron_cost_usd += cost;
                    }
                } else {
                    by_source.chat.runs += 1;
                    by_source.chat.prompt_tokens += usage.prompt_tokens;
                    by_source.chat.completion_tokens += usage.completion_tokens;
                    by_source.chat.total_tokens += effective_total;
                    by_source.chat.cached_tokens += usage.cached_tokens;
                    by_source.chat.cache_read_input_tokens += usage.cache_read_input_tokens;
                    by_source.chat.cache_creation_input_tokens += usage.cache_creation_input_tokens;
                    chat_cache_read_norm += run_cache_read;
                    if let Some(cost) = run_cost {
                        chat_has_cost = true;
                        chat_cost_usd += cost;
                    }
                }

                let day_key = started_at.get(..10).unwrap_or("unknown").to_string();
                let day = daily_map.entry(day_key).or_default();
                day.runs += 1;
                if is_cron {
                    day.cron_runs += 1;
                } else {
                    day.chat_runs += 1;
                }
                day.prompt_tokens += usage.prompt_tokens;
                day.completion_tokens += usage.completion_tokens;
                day.total_tokens += effective_total;
                day.cached_tokens += usage.cached_tokens;
                day.cache_read_input_tokens += usage.cache_read_input_tokens;
                day.cache_creation_input_tokens += usage.cache_creation_input_tokens;
                day.cache_read_norm += run_cache_read;
                if let Some(cost) = run_cost {
                    day.has_cost = true;
                    day.cost_usd += cost;
                }

                let m = model_map.entry(model_name).or_default();
                m.runs += 1;
                m.prompt_tokens += usage.prompt_tokens;
                m.completion_tokens += usage.completion_tokens;
                m.total_tokens += effective_total;
                m.cached_tokens += usage.cached_tokens;
                m.cache_read_input_tokens += usage.cache_read_input_tokens;
                m.cache_creation_input_tokens += usage.cache_creation_input_tokens;
                m.cache_read_norm += run_cache_read;
                if let Some(ttft) = ttft_ms
                    && ttft >= 0
                {
                    m.ttft_sum += ttft;
                    m.ttft_count += 1;
                }
                if let Some(dur) = duration_ms {
                    m.duration_sum += dur;
                    m.duration_count += 1;
                }
                if let Some(cost) = run_cost {
                    m.has_cost = true;
                    m.cost_usd += cost;
                }
            }
        }

        totals.avg_ttft_ms = (total_ttft_count > 0)
            .then(|| round_1(total_ttft_sum as f64 / total_ttft_count as f64));
        totals.avg_duration_ms =
            (total_dur_count > 0).then(|| round_1(total_dur_sum as f64 / total_dur_count as f64));
        totals.estimated_cost_usd = total_has_cost.then(|| round_6(total_cost_usd));
        totals.cache_read_tokens = total_cache_read_norm;
        totals.cache_hit_rate = cache_hit_rate(total_cache_read_norm, totals.prompt_tokens);
        by_source.chat.estimated_cost_usd = chat_has_cost.then(|| round_6(chat_cost_usd));
        by_source.cron.estimated_cost_usd = cron_has_cost.then(|| round_6(cron_cost_usd));
        by_source.chat.cache_read_tokens = chat_cache_read_norm;
        by_source.cron.cache_read_tokens = cron_cache_read_norm;
        by_source.chat.cache_hit_rate =
            cache_hit_rate(chat_cache_read_norm, by_source.chat.prompt_tokens);
        by_source.cron.cache_hit_rate =
            cache_hit_rate(cron_cache_read_norm, by_source.cron.prompt_tokens);

        let daily: Vec<DailyUsagePoint> = daily_map
            .into_iter()
            .map(|(date, acc)| DailyUsagePoint {
                date,
                runs: acc.runs,
                chat_runs: acc.chat_runs,
                cron_runs: acc.cron_runs,
                prompt_tokens: acc.prompt_tokens,
                completion_tokens: acc.completion_tokens,
                total_tokens: acc.total_tokens,
                cached_tokens: acc.cached_tokens,
                cache_read_input_tokens: acc.cache_read_input_tokens,
                cache_read_tokens: acc.cache_read_norm,
                cache_creation_input_tokens: acc.cache_creation_input_tokens,
                cache_hit_rate: cache_hit_rate(acc.cache_read_norm, acc.prompt_tokens),
                estimated_cost_usd: acc.has_cost.then(|| round_6(acc.cost_usd)),
            })
            .collect();

        let mut by_model: Vec<ModelUsageStat> = model_map
            .into_iter()
            .map(|(model, acc)| ModelUsageStat {
                model,
                runs: acc.runs,
                prompt_tokens: acc.prompt_tokens,
                completion_tokens: acc.completion_tokens,
                total_tokens: acc.total_tokens,
                cached_tokens: acc.cached_tokens,
                cache_read_input_tokens: acc.cache_read_input_tokens,
                cache_read_tokens: acc.cache_read_norm,
                cache_creation_input_tokens: acc.cache_creation_input_tokens,
                cache_hit_rate: cache_hit_rate(acc.cache_read_norm, acc.prompt_tokens),
                avg_ttft_ms: (acc.ttft_count > 0)
                    .then(|| round_1(acc.ttft_sum as f64 / acc.ttft_count as f64)),
                avg_duration_ms: (acc.duration_count > 0)
                    .then(|| round_1(acc.duration_sum as f64 / acc.duration_count as f64)),
                estimated_cost_usd: acc.has_cost.then(|| round_6(acc.cost_usd)),
            })
            .collect();
        by_model.sort_by(|a, b| {
            b.total_tokens
                .cmp(&a.total_tokens)
                .then_with(|| b.runs.cmp(&a.runs))
                .then_with(|| a.model.cmp(&b.model))
        });

        let mut tools = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT tool_name, mcp_server, COUNT(*) AS calls,
                            SUM(is_error) AS errors,
                            AVG(duration_ms) AS avg_ms,
                            MAX(duration_ms) AS max_ms
                     FROM tool_executions
                     WHERE created_at >= ?1 AND created_at <= ?2
                     GROUP BY tool_name, mcp_server
                     ORDER BY calls DESC, tool_name ASC",
                )
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;

            let rows = stmt
                .query_map(params![from_iso, to_iso], |row| {
                    let calls: i64 = row.get(2)?;
                    let errors: i64 = row.get(3)?;
                    let avg_ms: f64 = row.get(4)?;
                    let max_ms: i64 = row.get(5)?;
                    let error_rate = if calls > 0 {
                        round_4(errors as f64 / calls as f64)
                    } else {
                        0.0
                    };
                    Ok(ToolUsageStat {
                        tool_name: row.get(0)?,
                        mcp_server: row.get(1)?,
                        calls,
                        errors,
                        error_rate,
                        avg_duration_ms: round_1(avg_ms),
                        max_duration_ms: max_ms,
                    })
                })
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;

            for row in rows {
                tools.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
            }
        }

        let mut mcp_servers = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT mcp_server, COUNT(*) AS calls,
                            SUM(is_error) AS errors,
                            AVG(duration_ms) AS avg_ms
                     FROM tool_executions
                     WHERE mcp_server IS NOT NULL
                       AND created_at >= ?1 AND created_at <= ?2
                     GROUP BY mcp_server
                     ORDER BY calls DESC, mcp_server ASC",
                )
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;

            let rows = stmt
                .query_map(params![from_iso, to_iso], |row| {
                    let calls: i64 = row.get(1)?;
                    let errors: i64 = row.get(2)?;
                    let avg_ms: f64 = row.get(3)?;
                    let error_rate = if calls > 0 {
                        round_4(errors as f64 / calls as f64)
                    } else {
                        0.0
                    };
                    Ok(McpServerUsageStat {
                        server: row.get(0)?,
                        calls,
                        errors,
                        error_rate,
                        avg_duration_ms: round_1(avg_ms),
                    })
                })
                .map_err(|e| ZhermexError::Storage(e.to_string()))?;

            for row in rows {
                mcp_servers.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
            }
        }

        Ok(UsageStatsReport {
            from: from_iso.to_string(),
            to: to_iso.to_string(),
            totals,
            by_source,
            daily,
            by_model,
            tools,
            mcp_servers,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use tempfile::tempdir;

    #[test]
    fn legacy_state_db_migrates_cleanly_and_aggregates_usage() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("state.db");

        // Create a legacy state.db without ttft_ms, turns_count, or tool_executions
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                r#"
                CREATE TABLE sessions (
                    id TEXT PRIMARY KEY,
                    title TEXT NOT NULL,
                    source TEXT NOT NULL DEFAULT 'chat',
                    cron_id TEXT,
                    model_override TEXT,
                    archived INTEGER NOT NULL DEFAULT 0,
                    summary TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE TABLE runs (
                    id TEXT PRIMARY KEY,
                    session_id TEXT NOT NULL,
                    status TEXT NOT NULL,
                    started_at TEXT NOT NULL,
                    finished_at TEXT,
                    error TEXT,
                    last_seq INTEGER NOT NULL DEFAULT 0,
                    model_used TEXT,
                    usage_json TEXT
                );
                "#,
            )
            .unwrap();
        }

        // Opening with ProfileStore must apply idempotent migrations without error
        let store = ProfileStore::open(&db_path).unwrap();

        let chat_session = store.create_session("Chat thread", "chat").unwrap();
        let cron_session = store
            .create_session_for_cron("[Cron] Digest", "cron-1", None)
            .unwrap();

        let chat_run = store
            .create_run(&chat_session.id, "anthropic/claude-sonnet-4")
            .unwrap();
        store
            .finish_run_with_metrics(
                &chat_run.id,
                "completed",
                None,
                Some(&TokenUsage {
                    prompt_tokens: 1_000,
                    completion_tokens: 500,
                    total_tokens: 1_500,
                    cached_tokens: 700,
                    cache_creation_input_tokens: 50,
                    ..Default::default()
                }),
                Some(420),
                2,
                Some(4_200),
            )
            .unwrap();

        let cron_run = store
            .create_run(&cron_session.id, "deepseek/deepseek-chat")
            .unwrap();
        store
            .finish_run_with_metrics(
                &cron_run.id,
                "failed",
                Some("timeout"),
                Some(&TokenUsage {
                    prompt_tokens: 400,
                    completion_tokens: 100,
                    total_tokens: 500,
                    cache_read_input_tokens: 100,
                    ..Default::default()
                }),
                Some(180),
                1,
                None,
            )
            .unwrap();

        store
            .record_tool_execution(
                &chat_run.id,
                &chat_session.id,
                "tc-1",
                "read_file",
                None,
                12,
                false,
            )
            .unwrap();
        store
            .record_tool_execution(
                &chat_run.id,
                &chat_session.id,
                "tc-2",
                "mcp__donsetch__search",
                Some("donsetch"),
                250,
                false,
            )
            .unwrap();
        store
            .record_tool_execution(
                &chat_run.id,
                &chat_session.id,
                "tc-3",
                "mcp__donsetch__search",
                Some("donsetch"),
                500,
                true,
            )
            .unwrap();

        let loaded = store.get_run(&chat_run.id).unwrap().unwrap();
        assert_eq!(loaded.ttft_ms, Some(420));
        assert_eq!(loaded.turns_count, 2);
        assert_eq!(loaded.duration_ms, Some(4_200));
        // Legacy-style run without a persisted duration falls back to timestamps.
        let legacy = store.get_run(&cron_run.id).unwrap().unwrap();
        assert!(legacy.duration_ms.is_some_and(|d| d >= 0));

        let mut pricing = BTreeMap::new();
        pricing.insert(
            "anthropic/claude-sonnet-4".to_string(),
            ModelPricing {
                input_per_million_usd: 3.0,
                output_per_million_usd: 15.0,
            },
        );

        let report = store
            .query_usage_stats("2020-01-01T00:00:00Z", "2099-01-01T00:00:00Z", &pricing)
            .unwrap();

        assert_eq!(report.totals.runs_total, 2);
        assert_eq!(report.totals.runs_completed, 1);
        assert_eq!(report.totals.runs_failed, 1);
        assert_eq!(report.totals.turns_total, 3);
        assert_eq!(report.totals.prompt_tokens, 1_400);
        assert_eq!(report.totals.completion_tokens, 600);
        assert_eq!(report.totals.total_tokens, 2_000);
        assert_eq!(report.totals.cached_tokens, 700);
        assert_eq!(report.totals.cache_read_input_tokens, 100);
        assert_eq!(report.totals.cache_creation_input_tokens, 50);
        // Normalized cache read: 700 (OpenAI) + 100 (Anthropic) over 1400 prompt tokens.
        assert_eq!(report.totals.cache_hit_rate, Some(0.5714));
        assert_eq!(report.totals.avg_ttft_ms, Some(300.0));
        // (4200 + ~0ms fallback) / 2
        assert!(report.totals.avg_duration_ms.is_some_and(|d| d >= 2_100.0));
        assert!(report.totals.estimated_cost_usd.unwrap() > 0.01);

        assert_eq!(report.by_source.chat.runs, 1);
        assert_eq!(report.by_source.chat.total_tokens, 1_500);
        assert_eq!(report.by_source.cron.runs, 1);
        assert_eq!(report.by_source.cron.total_tokens, 500);

        assert_eq!(report.by_model.len(), 2);
        assert_eq!(report.by_model[0].model, "anthropic/claude-sonnet-4");

        assert_eq!(report.tools.len(), 2);
        assert_eq!(report.tools[0].tool_name, "mcp__donsetch__search");
        assert_eq!(report.tools[0].calls, 2);
        assert_eq!(report.tools[0].errors, 1);
        assert!((report.tools[0].error_rate - 0.5).abs() < 1e-6);
        assert_eq!(report.tools[0].avg_duration_ms, 375.0);
        assert_eq!(report.tools[0].max_duration_ms, 500);

        assert_eq!(report.mcp_servers.len(), 1);
        assert_eq!(report.mcp_servers[0].server, "donsetch");
        assert_eq!(report.mcp_servers[0].calls, 2);
        assert_eq!(report.mcp_servers[0].errors, 1);

        let (sessions_c, _msgs_c, runs_c) = store.counts_summary().unwrap();
        assert_eq!(sessions_c, 2);
        assert_eq!(runs_c, 2);
    }
}
