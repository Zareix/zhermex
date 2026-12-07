use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
#[cfg(test)]
use tracing_subscriber::EnvFilter;
use zhermex_core::{GlobalConfig, HomeLayout, LogFormat};
use zhermex_storage::{GlobalStore, ProfileStore, UserRole};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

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

#[tokio::main]
async fn main() -> Result<()> {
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
            zhermex_server::serve(home, bind).await?;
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
}
