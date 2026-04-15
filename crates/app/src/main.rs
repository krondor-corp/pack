use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

use pack_app::config::Config;
use pack_app::http::HttpServer;
use pack_app::runtime::{Service, ShutdownHandle};
use pack_app::state::AppState;
use pack_app::tasks::chunk_cleanup::ChunkCleanupService;
use pack_app::tasks::TaskWorker;

/// Defaults for noisy deps — overridable via `RUST_LOG` or `LOG_LEVEL`.
const DEFAULT_FILTER: &str = "info,\
    sqlx=warn,\
    hyper=warn,\
    hyper_util=warn,\
    h2=warn,\
    reqwest=warn,\
    tower=warn,\
    rustls=warn,\
    tokio_util=warn,\
    tungstenite=warn,\
    apalis_core::worker::context=warn";

fn init_logging(log_level: tracing::Level) -> Vec<tracing_appender::non_blocking::WorkerGuard> {
    let mut guards = Vec::new();

    let (stdout_writer, stdout_guard) = tracing_appender::non_blocking(std::io::stdout());
    guards.push(stdout_guard);

    // Build filter: default dep quieting + user-level for pack crates, overridden
    // by RUST_LOG if set.
    let base = format!("{DEFAULT_FILTER},pack_app={log_level},pack_core={log_level}");
    let stdout_filter = EnvFilter::builder().parse_lossy(
        std::env::var("RUST_LOG")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or(base),
    );

    let stdout_layer = tracing_subscriber::fmt::layer()
        .with_writer(stdout_writer)
        .with_target(false)
        .with_thread_ids(false)
        .with_thread_names(false)
        .with_timer(tracing_subscriber::fmt::time::uptime())
        .compact()
        .with_filter(stdout_filter);

    tracing_subscriber::registry().with(stdout_layer).init();

    std::panic::set_hook(Box::new(|panic| match panic.location() {
        Some(loc) => {
            tracing::error!(
                message = %panic,
                panic.file = loc.file(),
                panic.line = loc.line(),
                panic.column = loc.column(),
            );
        }
        None => tracing::error!(message = %panic),
    }));

    guards
}

/// Mask a password in a `postgres://user:pass@host/db`-style URL for logging.
fn mask_db_url(url: &str) -> String {
    if let Some(at) = url.find('@') {
        if let Some(scheme_end) = url.find("://") {
            let before = &url[..scheme_end + 3];
            let creds = &url[scheme_end + 3..at];
            let after = &url[at..];
            if let Some(colon) = creds.find(':') {
                return format!("{}{}:***{}", before, &creds[..colon], after);
            }
        }
    }
    url.to_string()
}

fn banner(config: &Config) {
    let version = env!("CARGO_PKG_VERSION");
    tracing::info!("─────────────────────────────────────────");
    tracing::info!("  pack v{version}");
    tracing::info!("  listen   {}", config.listen_address);
    tracing::info!("  host     {}", config.host_name);
    tracing::info!("  database {}", mask_db_url(&config.database_url));
    tracing::info!("  services http, tasks (chunk_embed, chat_completion, thread_title), chunk_cleanup, crdt_sync");
    tracing::info!("─────────────────────────────────────────");
}

#[tokio::main]
async fn main() {
    let config = match Config::from_env() {
        Ok(config) => config,
        Err(e) => {
            eprintln!("Error loading configuration: {e}");
            std::process::exit(1);
        }
    };

    let _guards = init_logging(config.log_level);

    banner(&config);

    let state = match AppState::from_config(&config).await {
        Ok(s) => s,
        Err(e) => {
            tracing::error!("failed to create app state: {e}");
            std::process::exit(3);
        }
    };

    let (mut handle, shutdown_rx) = ShutdownHandle::new();

    handle.push(
        "http",
        HttpServer::spawn(state.clone(), shutdown_rx.clone()),
    );
    handle.push(
        "tasks",
        TaskWorker::spawn(state.clone(), shutdown_rx.clone()),
    );
    handle.push(
        "chunk_cleanup",
        ChunkCleanupService::spawn(state.clone(), shutdown_rx.clone()),
    );

    // Spawn CRDT doc sync persist loop
    let sync = state.sync.clone();
    let sync_shutdown = shutdown_rx.clone();
    handle.push(
        "crdt_sync",
        tokio::spawn(async move {
            sync.run_persist_loop(sync_shutdown).await;
        }),
    );

    handle.wait().await;
}
