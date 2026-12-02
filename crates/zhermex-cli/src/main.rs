use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use tracing_subscriber::EnvFilter;
use zhermex_core::HomeLayout;
use zhermex_storage::{GlobalStore, ProfileStore, UserRole};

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
    init_tracing();

    let cli = Cli::parse();
    let home = HomeLayout::resolve(cli.home)?;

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
                let profile = store.create_profile(&u.id, &slug, &display_name)?;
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
    }

    Ok(())
}

fn init_tracing() {
    let filter = EnvFilter::try_from_env("ZHERMEX_LOG")
        .or_else(|_| EnvFilter::try_from_default_env())
        .unwrap_or_else(|_| EnvFilter::new("zhermex=info,tower_http=info"));

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .compact()
        .init();
}
