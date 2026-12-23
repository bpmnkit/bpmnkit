//! Reebe Server — drop-in REST API replacement for the Zeebe workflow engine.
//!
//! # Usage
//!
//! ```bash
//! reebe-server --config config.toml
//! # or with environment variables:
//! REEBE_DATABASE_URL=postgres://zeebe:zeebe@localhost:5432/zeebe reebe-server
//! ```

mod config;

use clap::Parser;
use config::Config;
use reebe_api::{access::is_loopback_host, AccessPolicy};
use std::sync::Arc;
use tokio::signal;
use tracing::info;

#[derive(Parser)]
#[command(name = "reebe-server", about = "Reebe workflow engine server")]
struct Cli {
    #[arg(short, long, default_value = "config.toml")]
    config: String,
    #[arg(short, long, env = "REEBE_PORT", default_value = "8080")]
    port: u16,
    /// Port of the Zeebe gRPC gateway. Must differ from `--port`.
    #[arg(long, env = "REEBE_GRPC_PORT", default_value = "26500")]
    grpc_port: u16,
    /// Address to listen on [default: 127.0.0.1, this machine only].
    #[arg(long, env = "REEBE_HOST")]
    host: Option<String>,
    /// Browser origins that may use the REST API besides first-party and local ones,
    /// comma-separated; `*` allows every website.
    #[arg(long, env = "REEBE_ALLOWED_ORIGINS", value_delimiter = ',')]
    allowed_origins: Option<Vec<String>>,
    /// Extra `Host` names the REST API answers to, comma-separated.
    #[arg(long, env = "REEBE_ALLOWED_HOSTS", value_delimiter = ',')]
    allowed_hosts: Option<Vec<String>>,
    #[arg(long, env = "REEBE_DATABASE_URL")]
    database_url: Option<String>,
    /// Use a built-in SQLite database stored in the OS app-data directory.
    /// No external database required — great for quick experimentation.
    #[cfg(feature = "embedded")]
    #[arg(long, env = "REEBE_EMBEDDED", default_value = "true")]
    embedded: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Initialize tracing
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("reebe=info".parse()?)
                .add_directive("reebe_server=info".parse()?)
                .add_directive("reebe_engine=info".parse()?)
                .add_directive("reebe_api=info".parse()?),
        )
        .init();

    let cli = Cli::parse();

    info!(
        version = env!("CARGO_PKG_VERSION"),
        "Starting Reebe workflow engine server"
    );

    // Load config from file or defaults
    let mut cfg = load_config(&cli.config)?;

    // Override with CLI/env
    cfg.server.port = cli.port;
    if let Some(host) = cli.host {
        cfg.server.host = host;
    }
    if let Some(origins) = cli.allowed_origins {
        cfg.server.allowed_origins = origins;
    }
    if let Some(hosts) = cli.allowed_hosts {
        cfg.server.allowed_hosts = hosts;
    }
    if !is_loopback_host(&cfg.server.host) && !cfg.auth.enabled {
        tracing::warn!(
            host = %cfg.server.host,
            "Listening beyond this machine without authentication: whoever can reach the port controls the engine"
        );
    }
    if cli.grpc_port == cli.port {
        anyhow::bail!(
            "REST and gRPC cannot share port {}: pass a different --port or --grpc-port",
            cli.port
        );
    }

    #[cfg(feature = "embedded")]
    if cli.embedded && cli.database_url.is_none() {
        let data_dir = directories::ProjectDirs::from("", "", "reebe")
            .map(|p| p.data_dir().to_owned())
            .unwrap_or_else(|| std::path::PathBuf::from(".reebe"));
        std::fs::create_dir_all(&data_dir).expect("failed to create embedded database directory");
        let db_path = data_dir.join("reebe.db");
        cfg.database.url = format!("sqlite://{}", db_path.display());
        info!(path = %db_path.display(), "Using embedded SQLite database");
    }

    if let Some(url) = cli.database_url {
        cfg.database.url = url;
    }

    info!(port = cfg.server.port, "Configuration loaded");

    // Connect to database
    let db_config = reebe_db::DbConfig::from(&cfg.database);
    let pool = reebe_db::create_pool(&db_config).await?;
    info!("Connected to database");

    // Connect to read replica if configured.
    let replica_pool: Option<reebe_db::DbPool> =
        if let Some(ref replica_url) = cfg.database.replica_url {
            match reebe_db::pool::create_replica_pool(&db_config, replica_url).await {
                Ok(p) => {
                    info!("Connected to read replica");
                    Some(p)
                }
                Err(e) => {
                    tracing::warn!(
                        "Could not connect to read replica: {}; all reads go to primary",
                        e
                    );
                    None
                }
            }
        } else {
            None
        };

    // Run migrations
    reebe_db::pool::run_migrations(&pool).await?;
    info!("Database migrations applied");

    // Create one engine per partition.
    let partition_count = cfg.engine.partition_count as usize;
    let mut engine_handles: Vec<Arc<reebe_engine::EngineHandle>> = Vec::new();

    // Partition IDs are 1-based to match Zeebe's convention and existing seed data.
    let backend = std::sync::Arc::new(reebe_db::SqlxBackend::new(pool.clone()));
    for pid in 1..=(partition_count as i16) {
        reebe_engine::replay::check_and_log_replay_status(&pool, pid).await;
        let (engine, handle) =
            reebe_engine::Engine::new(backend.clone(), pid, Arc::new(reebe_engine::RealClock));
        let engine = Arc::new(engine);
        let engine_clone = engine.clone();
        tokio::spawn(async move {
            engine_clone.run().await;
        });
        engine_handles.push(Arc::new(handle));
    }

    let primary_engine = engine_handles[0].clone();

    // Start one scheduler per partition.
    for handle in &engine_handles {
        let scheduler = reebe_engine::scheduler::Scheduler::new(
            backend.clone(),
            (**handle).clone(),
            Arc::new(reebe_engine::RealClock),
        );
        tokio::spawn(async move {
            scheduler.run().await;
        });
    }

    let access = AccessPolicy::new(
        &cfg.server.host,
        &cfg.server.allowed_origins,
        &cfg.server.allowed_hosts,
    );

    // REST and gRPC ask for the same credentials.
    let auth = Arc::new(reebe_api::AuthState::new(cfg.auth, pool.clone()).await);

    // Create HTTP app
    let app = reebe_api::create_app_with_auth(
        primary_engine.clone(),
        engine_handles,
        partition_count,
        pool.clone(),
        replica_pool,
        auth.clone(),
        access,
    );

    // Start the gRPC gateway (26500, the Zeebe standard, unless --grpc-port says otherwise)
    let grpc_state = reebe_grpc::GatewayState {
        engine: primary_engine,
        pool,
        partition_count,
    };
    let grpc_addr = socket_addr(&cfg.server.host, cli.grpc_port).await?;
    tokio::spawn(async move {
        info!(addr = %grpc_addr, "gRPC gateway listening");
        if let Err(e) = reebe_grpc::serve(grpc_state, auth, grpc_addr).await {
            tracing::error!("gRPC server error: {}", e);
        }
    });

    // Start HTTP server
    let addr = socket_addr(&cfg.server.host, cfg.server.port).await?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!(addr = %addr, "Listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    tracing::info!("HTTP server stopped, shutdown complete");

    Ok(())
}

/// The address for a host name or an IP address, with or without the brackets of IPv6.
async fn socket_addr(host: &str, port: u16) -> anyhow::Result<std::net::SocketAddr> {
    let name = host.trim_start_matches('[').trim_end_matches(']');
    tokio::net::lookup_host((name, port))
        .await
        .map_err(|e| anyhow::anyhow!("Cannot listen on \"{host}\": {e}"))?
        .next()
        .ok_or_else(|| anyhow::anyhow!("Cannot listen on \"{host}\": no address found"))
}

async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    tracing::info!("Shutdown signal received, starting graceful shutdown");
}

/// The config file, or the defaults when there is none. A file that cannot be used is an
/// error: the defaults have authentication off, whatever the file says.
fn load_config(path: &str) -> anyhow::Result<Config> {
    match std::fs::read_to_string(path) {
        Ok(content) => toml::from_str::<Config>(&content).map_err(|e| {
            let line = e.span().map_or(1, |span| {
                1 + content
                    .bytes()
                    .take(span.start)
                    .filter(|b| *b == b'\n')
                    .count()
            });
            // Only the message: the error's full text quotes the line, which may hold the
            // database password.
            anyhow::anyhow!(
                "Could not parse config file {path}, line {line}: {}",
                e.message()
            )
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            tracing::info!("Config file {} not found; using defaults", path);
            Ok(Config::default())
        }
        Err(e) => anyhow::bail!("Could not read config file {path}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(name: &str, content: &str) -> anyhow::Result<Config> {
        let path = std::env::temp_dir().join(format!("reebe-{}-{name}.toml", std::process::id()));
        std::fs::write(&path, content).unwrap();
        let config = load_config(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        config
    }

    #[test]
    fn a_config_file_that_does_not_parse_is_an_error_without_its_values() {
        let example = include_str!("../../../config.example.toml");
        assert!(!load("example", example).unwrap().auth.enabled);
        let defaults = load_config("/nonexistent/reebe.toml").unwrap();
        assert_eq!(defaults.server.host, "127.0.0.1");

        let auth = format!("{example}\n[auth]\nenabled = true\nmethod = \"basic\"\n");
        assert!(load("auth", &auth).unwrap().auth.enabled);
        let unknown_method = auth.replace("\"basic\"", "\"Basic\"");
        assert!(load("method", &unknown_method).is_err());
        let misspelt = auth.replace("enabled", "enable");
        assert!(load("key", &misspelt).is_err());
        let oidc = "[auth.oidc]\nissuer_url = \"https://id.example\"\n";
        let oidc = format!("{example}\n{oidc}audience = \"reebe\"\n");
        assert!(load("oidc", &oidc).is_ok());
        assert!(load("audience", &oidc.replace("audience", "audiences")).is_err());

        let error = load(
            "secret",
            "[database]\nurl = \"postgres://u:secret@h/db\" oops\n",
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("line 2"), "{error}");
        assert!(!error.contains("secret@"), "{error}");
    }
}
