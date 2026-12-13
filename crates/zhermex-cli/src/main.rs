use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
#[cfg(test)]
use tracing_subscriber::EnvFilter;
use zhermex_core::{GlobalConfig, HomeLayout, LogFormat};
use zhermex_storage::{GlobalStore, ProfileStore, UserRole};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

// `mi_option_purge_delay` in mimalloc v3 (`mimalloc.h`) sits directly before
// `mi_option_use_numa_nodes` (= 16) and is not exported as a named constant by
// `libmimalloc-sys`. Guard the enum offset at compile time.
const MI_OPTION_PURGE_DELAY: libmimalloc_sys::mi_option_t = 15;
const _: () = assert!(libmimalloc_sys::mi_option_use_numa_nodes == MI_OPTION_PURGE_DELAY + 1);

const MIN_WORKER_THREADS: usize = 2;
const DEFAULT_MAX_WORKER_THREADS: usize = 4;
const MAX_WORKER_THREADS: usize = 64;

/// Tunes mimalloc defaults before Tokio spawns worker threads.
///
/// Transparent Huge Pages are already disabled at compile time via `mimalloc`'s
/// `no_thp` feature (avoiding 2 MiB THP RSS inflation on Linux). Setting
/// `purge_delay = 0` via `mi_option_set_default` returns freed arena pages to
/// the OS immediately instead of retaining them across idle periods, while
/// still honoring any explicit `MIMALLOC_PURGE_DELAY` environment override.
fn configure_allocator() {
    // SAFETY: Called once at the start of `main()` while single-threaded,
    // honoring mimalloc's non-thread-safe option initialization contract.
    unsafe {
        libmimalloc_sys::mi_option_set_default(MI_OPTION_PURGE_DELAY, 0);
    }
}

/// Forces an arena-wide mimalloc collection/purge so retired or abandoned pages
/// from cross-thread Tokio work-stealing are returned to the OS while idle.
fn reclaim_allocator_memory() {
    // SAFETY: `mi_collect` is thread-safe and safe to invoke from any thread.
    unsafe {
        libmimalloc_sys::mi_collect(true);
    }
}

/// Computes the Tokio worker thread count for the server runtime.
///
/// Capping the default at 4 workers avoids spawning 12–64 idle per-thread
/// mimalloc heaps (`theap`) on multi-core hosts for an I/O-bound personal
/// agent. Users can override this explicitly via `ZHERMEX_WORKER_THREADS`.
fn resolve_worker_threads(available_cpus: usize, env_override: Option<&str>) -> usize {
    if let Some(raw) = env_override
        && let Ok(parsed) = raw.trim().parse::<usize>()
        && parsed > 0
    {
        return parsed.clamp(1, MAX_WORKER_THREADS);
    }
    available_cpus.clamp(MIN_WORKER_THREADS, DEFAULT_MAX_WORKER_THREADS)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum CliLogFormat {
    /// Human-readable compact logs
    #[value(alias = "text")]
    Compact,
    /// Structured newline-delimited JSON logs
    Json,
}

impl From<CliLogFormat> for LogFormat {
    fn from(value: CliLogFormat) -> Self {
        match value {
            CliLogFormat::Compact => Self::Compact,
            CliLogFormat::Json => Self::Json,
        }
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "zhermex",
    version,
    about = "Lightweight autonomous personal AI agent"
)]
struct Cli {
    /// Override ZHERMEX_HOME directory (default: ~/.zhermex)
    #[arg(long, env = "ZHERMEX_HOME", global = true)]
    home: Option<PathBuf>,

    /// Log output format (compact or json; overrides server.log_format in config.yaml)
    #[arg(long, env = "ZHERMEX_LOG_FORMAT", value_enum, global = true)]
    log_format: Option<CliLogFormat>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Start the Zhermex HTTP/SSE daemon & embedded webapp
    Serve {
        /// Bind address override (e.g. 0.0.0.0:8787)
        #[arg(long, env = "ZHERMEX_BIND")]
        bind: Option<String>,
    },

    /// Initialize ZHERMEX_HOME and default configuration
    Init,

    /// Manage users
    User {
        #[command(subcommand)]
        action: UserAction,
    },

    /// Manage isolated profiles
    Profile {
        #[command(subcommand)]
        action: ProfileAction,
    },

    /// Export the OpenAPI 3.1 JSON specification
    Openapi {
        /// Write spec to file instead of stdout
        #[arg(short, long)]
        output: Option<PathBuf>,
    },

    /// Inspect or run storage retention and SQLite vacuum across profiles
    Maintenance {
        /// Preview what configured retention cutoffs would remove (no changes)
        #[arg(long, conflicts_with_all = ["apply", "vacuum"])]
        dry_run: bool,
        /// Apply the retention cutoffs configured in config.yaml (`storage.retention`)
        #[arg(long)]
        apply: bool,
        /// Reclaim free SQLite pages (`incremental_vacuum` or full `VACUUM`)
        #[arg(long)]
        vacuum: bool,
        /// Restrict maintenance to a single profile slug
        #[arg(long)]
        profile: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum UserAction {
    /// Create a user and provision their default profile
    Create {
        username: String,
        #[arg(long)]
        password: String,
        #[arg(long)]
        admin: bool,
        #[arg(long)]
        profile_slug: Option<String>,
    },
    /// Set a new password for an existing user
    SetPassword {
        username: String,
        #[arg(long)]
        password: String,
    },
}

#[derive(Debug, Subcommand)]
enum ProfileAction {
    /// List profiles (all or for a specific user)
    List {
        #[arg(long)]
        user: Option<String>,
    },

    /// Create a new isolated profile for an existing user
    Create {
        slug: String,
        #[arg(long)]
        user: String,
        #[arg(long)]
        name: Option<String>,
    },
}

fn main() -> Result<()> {
    configure_allocator();

    let available = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(MIN_WORKER_THREADS);
    let env_override = std::env::var("ZHERMEX_WORKER_THREADS").ok();
    let worker_threads = resolve_worker_threads(available, env_override.as_deref());

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(worker_threads)
        .enable_all()
        .build()
        .context("failed to build Tokio runtime")?;

    runtime.block_on(async_main())
}

async fn async_main() -> Result<()> {
    let cli = Cli::parse();

    if let Commands::Openapi { output } = cli.command {
        let json = zhermex_server::openapi_json_pretty()?;
        if let Some(path) = output {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)
                    .with_context(|| format!("failed to create directory {}", parent.display()))?;
            }
            std::fs::write(&path, format!("{json}\n"))
                .with_context(|| format!("failed to write {}", path.display()))?;
        } else {
            println!("{json}");
        }
        return Ok(());
    }

    let home = HomeLayout::resolve(cli.home)?;

    let loaded_cfg = GlobalConfig::load_if_exists(&home.config_path())
        .ok()
        .flatten();
    let log_format = resolve_log_format(cli.log_format, &home);
    let otlp_cfg = if matches!(cli.command, Commands::Serve { .. }) {
        loaded_cfg.as_ref().map(|c| c.observability.otlp.clone())
    } else {
        None
    };
    let _telemetry_guard = zhermex_server::telemetry::init_telemetry(log_format, otlp_cfg.as_ref());

    match cli.command {
        Commands::Serve { bind } => {
            zhermex_server::serve_with_memory_reclaim(home, bind, Some(reclaim_allocator_memory))
                .await?;
        }
        Commands::Init => {
            home.ensure_initialized()?;
            let _ = GlobalStore::open(&home.global_db_path())?;
            println!("Initialized Zhermex home at {}", home.root().display());
            println!("Config: {}", home.config_path().display());
            println!("Global DB: {}", home.global_db_path().display());
        }
        Commands::User { action } => match action {
            UserAction::Create {
                username,
                password,
                admin,
                profile_slug,
            } => {
                home.ensure_initialized()?;
                let store = GlobalStore::open(&home.global_db_path())?;
                let slug = profile_slug.unwrap_or_else(|| {
                    if store.user_count().unwrap_or(0) == 0 {
                        "default".to_string()
                    } else {
                        username.to_lowercase()
                    }
                });
                let role = if admin {
                    UserRole::Admin
                } else {
                    UserRole::User
                };
                let display = if slug == "default" {
                    "Default".to_string()
                } else {
                    username.clone()
                };

                let (user, profile) = store.create_user_with_default_profile(
                    &username, &password, role, &slug, &display,
                )?;
                let layout = home.profile(&profile.slug)?;
                layout.ensure_initialized()?;
                let _ = ProfileStore::open(&layout.state_db_path())?;

                println!(
                    "Created user '{}' (role: {:?}) with profile '{}' at {}",
                    user.username,
                    user.role,
                    profile.slug,
                    layout.root().display()
                );
            }
            UserAction::SetPassword { username, password } => {
                let store = GlobalStore::open(&home.global_db_path())?;
                let updated = store.set_password_for_username(&username, &password)?;
                if updated {
                    println!("Password updated for user '{username}'");
                } else {
                    anyhow::bail!("user '{username}' not found");
                }
            }
        },
        Commands::Profile { action } => match action {
            ProfileAction::List { user } => {
                let store = GlobalStore::open(&home.global_db_path())?;
                let profiles = if let Some(username) = user {
                    let u = store
                        .get_user_by_username(&username)?
                        .with_context(|| format!("user '{username}' not found"))?;
                    store.list_profiles_for_user(&u.id)?
                } else {
                    store.list_all_profiles()?
                };

                if profiles.is_empty() {
                    println!("No profiles found.");
                } else {
                    for p in profiles {
                        println!("{}\t{}\t(id: {})", p.slug, p.display_name, p.id);
                    }
                }
            }
            ProfileAction::Create { slug, user, name } => {
                let store = GlobalStore::open(&home.global_db_path())?;
                let Some(u) = store.get_user_by_username(&user)? else {
                    bail!("user '{user}' not found");
                };
                let display_name = name.unwrap_or_else(|| slug.clone());
                let profile = store.create_profile(&u.id, &slug, &display_name, None)?;
                let layout = home.profile(&profile.slug)?;
                layout.ensure_initialized()?;
                let _ = ProfileStore::open(&layout.state_db_path())?;

                println!(
                    "Created profile '{}' for user '{}' at {}",
                    profile.slug,
                    u.username,
                    layout.root().display()
                );
            }
        },
        Commands::Openapi { .. } => unreachable!("handled before tracing initialization"),
        Commands::Maintenance {
            dry_run,
            apply,
            vacuum,
            profile,
        } => {
            let cfg = loaded_cfg.unwrap_or_default();
            run_cli_maintenance(&home, &cfg, dry_run, apply, vacuum, profile.as_deref())?;
        }
    }

    Ok(())
}

fn run_cli_maintenance(
    home: &HomeLayout,
    cfg: &GlobalConfig,
    dry_run: bool,
    apply: bool,
    vacuum: bool,
    only_profile: Option<&str>,
) -> Result<()> {
    let preview_only = dry_run || (!apply && !vacuum);
    let mut slugs = Vec::new();
    if let Some(slug) = only_profile {
        let layout = home.profile(slug)?;
        if !layout.state_db_path().is_file() {
            bail!(
                "profile '{slug}' has no state.db at {}",
                layout.state_db_path().display()
            );
        }
        slugs.push(slug.to_string());
    } else if home.profiles_dir().is_dir() {
        for entry in std::fs::read_dir(home.profiles_dir())? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() && path.join("state.db").is_file() {
                slugs.push(entry.file_name().to_string_lossy().to_string());
            }
        }
        slugs.sort();
    }

    if slugs.is_empty() {
        println!(
            "No profile databases found under {}.",
            home.profiles_dir().display()
        );
        return Ok(());
    }

    let retention = cfg.storage.retention;
    let now = chrono::Utc::now();

    for slug in slugs {
        let layout = home.profile(&slug)?;
        let db_path = layout.state_db_path();
        let store = ProfileStore::open_with_options(&db_path, cfg.storage.auto_vacuum_migrate)?;
        let stats = store.storage_stats()?;
        let db_bytes = std::fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);

        println!(
            "Profile '{slug}': state.db={} B, sessions={}, messages={}, runs={}, run_events={}, freelist={} pages ({} B), auto_vacuum={}",
            db_bytes,
            stats.sessions_count,
            stats.messages_count,
            stats.runs_count,
            stats.run_events_count,
            stats.freelist_pages,
            stats.free_bytes,
            stats.auto_vacuum
        );

        if preview_only {
            if !retention.has_any_cutoff() {
                println!(
                    "  [dry-run] No retention cutoffs configured in config.yaml (storage.retention)."
                );
            } else {
                let plan = store.preview_retention(&retention, now)?;
                println!(
                    "  [dry-run] Would delete: {} sessions ({} archived, {} inactive), {} messages, {} run_events, {} upload files (retention.enabled={})",
                    plan.sessions_deleted,
                    plan.archived_sessions,
                    plan.inactive_sessions,
                    plan.messages_deleted,
                    plan.run_events_deleted,
                    plan.attachment_files.len(),
                    retention.enabled
                );
            }
            continue;
        }

        let mut upload_freed_bytes = 0u64;
        let mut applied_outcome = None;
        if apply {
            if !retention.has_any_cutoff() {
                println!(
                    "  [apply] No retention cutoffs configured in config.yaml (storage.retention); nothing to delete."
                );
            } else {
                let outcome = store.apply_retention(&retention, now)?;
                let uploads_dir = layout.uploads_dir();
                for name in &outcome.attachment_files {
                    let p = uploads_dir.join(name);
                    if let Ok(meta) = std::fs::metadata(&p) {
                        upload_freed_bytes = upload_freed_bytes.saturating_add(meta.len());
                    }
                    let _ = std::fs::remove_file(p);
                }
                println!(
                    "  [apply] Deleted: {} sessions ({} archived, {} inactive), {} messages, {} run_events, {} upload files ({} B)",
                    outcome.sessions_deleted,
                    outcome.archived_sessions,
                    outcome.inactive_sessions,
                    outcome.messages_deleted,
                    outcome.run_events_deleted,
                    outcome.attachment_files.len(),
                    upload_freed_bytes
                );
                applied_outcome = Some(outcome);
            }
        }

        let mut vacuum_freed_bytes = 0u64;
        if vacuum {
            let vac = store.vacuum_free_pages(0, false)?;
            store.checkpoint_wal_passive()?;
            vacuum_freed_bytes = vac.freed_bytes;
            tracing::info!(
                event = "storage.vacuum.completed",
                profile = %slug,
                mode = vac.mode,
                pages_freed = vac.pages_freed,
                freed_bytes = vac.freed_bytes,
                duration_ms = vac.duration_ms,
                "storage.vacuum.completed"
            );
            println!(
                "  [vacuum] mode={}, pages_freed={}, freed_bytes={} B, duration={} ms",
                vac.mode, vac.pages_freed, vac.freed_bytes, vac.duration_ms
            );
        }

        if let Some(outcome) = applied_outcome
            && !outcome.is_empty()
        {
            tracing::info!(
                event = "storage.retention.removed",
                profile = %slug,
                sessions = outcome.sessions_deleted,
                messages = outcome.messages_deleted,
                run_events = outcome.run_events_deleted,
                run_events_days = ?retention.run_events_days,
                freed_bytes = upload_freed_bytes.saturating_add(vacuum_freed_bytes),
                "storage.retention.removed"
            );
        }
    }

    Ok(())
}

fn resolve_log_format(cli_override: Option<CliLogFormat>, home: &HomeLayout) -> LogFormat {
    if let Some(fmt) = cli_override {
        return fmt.into();
    }

    GlobalConfig::load_if_exists(&home.config_path())
        .ok()
        .flatten()
        .map(|cfg| cfg.server.log_format)
        .unwrap_or_default()
}

#[cfg(test)]
fn build_tracing_subscriber<W>(
    format: LogFormat,
    filter: EnvFilter,
    writer: W,
) -> Box<dyn tracing::Subscriber + Send + Sync>
where
    W: for<'writer> tracing_subscriber::fmt::MakeWriter<'writer> + Send + Sync + 'static,
{
    match format {
        LogFormat::Compact => Box::new(
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_target(false)
                .with_writer(writer)
                .compact()
                .finish(),
        ),
        LogFormat::Json => Box::new(
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_target(true)
                .with_ansi(false)
                .with_writer(writer)
                .json()
                .flatten_event(true)
                .with_current_span(true)
                .with_span_list(false)
                .finish(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::{Arc, Mutex};

    use super::*;
    use tempfile::tempdir;

    #[derive(Clone, Default)]
    struct BufferWriter(Arc<Mutex<Vec<u8>>>);

    struct BufferGuard(Arc<Mutex<Vec<u8>>>);

    impl io::Write for BufferGuard {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for BufferWriter {
        type Writer = BufferGuard;

        fn make_writer(&'a self) -> Self::Writer {
            BufferGuard(self.0.clone())
        }
    }

    impl BufferWriter {
        fn into_string(self) -> String {
            let bytes = self.0.lock().unwrap().clone();
            String::from_utf8(bytes).unwrap()
        }
    }

    #[test]
    fn cli_parses_log_format_flag() {
        let parsed = Cli::try_parse_from(["zhermex", "--log-format", "json", "serve"]).unwrap();
        assert_eq!(parsed.log_format, Some(CliLogFormat::Json));

        let parsed_after_subcmd =
            Cli::try_parse_from(["zhermex", "serve", "--log-format", "text"]).unwrap();
        assert_eq!(parsed_after_subcmd.log_format, Some(CliLogFormat::Compact));
    }

    #[test]
    fn resolve_log_format_respects_precedence() {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());

        // No config.yaml yet -> defaults to compact
        assert_eq!(resolve_log_format(None, &home), LogFormat::Compact);
        assert_eq!(
            resolve_log_format(Some(CliLogFormat::Json), &home),
            LogFormat::Json
        );

        // config.yaml sets json -> used when CLI/env override is absent
        let mut cfg = GlobalConfig::default();
        cfg.server.log_format = LogFormat::Json;
        cfg.save(&home.config_path(), None).unwrap();

        assert_eq!(resolve_log_format(None, &home), LogFormat::Json);
        // CLI/env compact overrides config.yaml json
        assert_eq!(
            resolve_log_format(Some(CliLogFormat::Compact), &home),
            LogFormat::Compact
        );
    }

    #[test]
    fn json_subscriber_emits_structured_ndjson_without_ansi() {
        let writer = BufferWriter::default();
        let subscriber =
            build_tracing_subscriber(LogFormat::Json, EnvFilter::new("info"), writer.clone());

        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!("http_request", method = "GET", uri = "/api/v1/health");
            let _entered = span.enter();
            tracing::info!(addr = "127.0.0.1:8787", "zhermex server listening");
        });

        let output = writer.into_string();
        assert!(
            !output.contains('\x1b'),
            "JSON logs must not contain ANSI escapes"
        );

        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines.len(), 1);

        let value: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(value["level"], "INFO");
        assert_eq!(value["message"], "zhermex server listening");
        assert_eq!(value["addr"], "127.0.0.1:8787");
        assert!(value["timestamp"].is_string());
        assert!(value["target"].is_string());
        assert_eq!(value["span"]["name"], "http_request");
        assert_eq!(value["span"]["method"], "GET");
        assert_eq!(value["span"]["uri"], "/api/v1/health");
    }

    #[test]
    fn compact_subscriber_emits_plain_log_line() {
        let writer = BufferWriter::default();
        let subscriber =
            build_tracing_subscriber(LogFormat::Compact, EnvFilter::new("info"), writer.clone());

        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(addr = "127.0.0.1:8787", "zhermex server listening");
        });

        let output = writer.into_string();
        assert!(output.contains("zhermex server listening"));
        assert!(serde_json::from_str::<serde_json::Value>(output.trim()).is_err());
    }

    #[test]
    fn cli_parses_openapi_subcommand() {
        let parsed =
            Cli::try_parse_from(["zhermex", "openapi", "-o", "wiki/openapi.json"]).unwrap();
        assert!(matches!(
            parsed.command,
            Commands::Openapi { output: Some(ref p) } if p == &PathBuf::from("wiki/openapi.json")
        ));

        let spec = zhermex_server::openapi_json_pretty().unwrap();
        let value: serde_json::Value = serde_json::from_str(&spec).unwrap();
        assert_eq!(value["info"]["title"], "Zhermex API");
        assert!(value["paths"]["/api/v1/health"].is_object());
    }

    #[test]
    fn resolve_worker_threads_caps_defaults_and_honors_override() {
        assert_eq!(resolve_worker_threads(1, None), 2);
        assert_eq!(resolve_worker_threads(2, None), 2);
        assert_eq!(resolve_worker_threads(3, None), 3);
        assert_eq!(resolve_worker_threads(4, None), 4);
        assert_eq!(resolve_worker_threads(12, None), 4);
        assert_eq!(resolve_worker_threads(64, None), 4);

        assert_eq!(resolve_worker_threads(12, Some("1")), 1);
        assert_eq!(resolve_worker_threads(12, Some(" 8 ")), 8);
        assert_eq!(resolve_worker_threads(12, Some("999")), 64);
        assert_eq!(resolve_worker_threads(12, Some("0")), 4);
        assert_eq!(resolve_worker_threads(12, Some("invalid")), 4);
    }

    #[test]
    fn allocator_tuning_and_reclaim_work() {
        if std::env::var_os("MIMALLOC_PURGE_DELAY").is_none() {
            configure_allocator();
            let delay = unsafe { libmimalloc_sys::mi_option_get(MI_OPTION_PURGE_DELAY) };
            assert_eq!(delay, 0);
        }
        // Allocate and drop a multi-MiB buffer, then ensure forced collection succeeds.
        let buf = vec![0xABu8; 4 * 1024 * 1024];
        assert_eq!(buf.len(), 4 * 1024 * 1024);
        drop(buf);
        reclaim_allocator_memory();
    }
}
