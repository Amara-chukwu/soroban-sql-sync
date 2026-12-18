#![allow(dead_code, unused_imports)]

mod api;
mod config;
mod ingest;
mod metrics;
mod storage;
mod types;

// With `panic = "abort"`, a panic in one request handler would kill the whole
// process instead of becoming a 500 (see `[profile.release]` in Cargo.toml).
#[cfg(not(panic = "unwind"))]
compile_error!("soroban-sql-sync must be built with panic = \"unwind\"");

use anyhow::Result;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tracing::{error, info};

#[tokio::main]
async fn main() -> Result<()> {
    // Load .env if present; real environment variables take precedence.
    dotenvy::dotenv().ok();

    if std::env::args().nth(1).as_deref() == Some("backfill") {
        tracing_subscriber::fmt::init();
        return ingest::backfill::run(&std::env::args().skip(2).collect::<Vec<_>>()).await;
    }

    // Initialize tracing
    tracing_subscriber::fmt::init();

    info!("Soroban SQL Sync starting");

    // Load configuration from environment
    let config = config::Config::from_env()?;
    info!("Config loaded: {:?}", config);

    // Initialize database connection pool
    let db_pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await?;

    info!("Database connection pool initialized");

    // Run migrations
    sqlx::migrate!("./migrations")
        .run(&db_pool)
        .await
        .map_err(|e| {
            error!("Migration failed: {}", e);
            anyhow::anyhow!("Database migrations failed: {}", e)
        })?;

    info!("Database migrations completed successfully");

    // SIGINT or SIGTERM flips this once; the API and the listener both watch it.
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    tokio::spawn(async move {
        shutdown_signal().await;
        info!("Shutdown signal received; stopping the REST API and the listener");
        let _ = shutdown_tx.send(true);
    });

    let listener_status = ingest::ListenerStatus::default();
    let app = api::create_router(
        db_pool.clone(),
        listener_status.clone(),
        &config.cors_allowed_origins,
    );
    let tcp = TcpListener::bind(config.api_addr).await?;
    info!("REST API listening on http://{}", config.api_addr);
    let api = async {
        axum::serve(tcp, app)
            .with_graceful_shutdown(shutdown_requested(shutdown_rx.clone()))
            .await
            .map_err(|e| anyhow::anyhow!("REST API failed: {e}"))
    };

    let event_listener = ingest::EventListener::new(config.clone())
        .with_pool(db_pool.clone())
        .with_status(listener_status);
    let ingestion = async {
        event_listener
            .run(shutdown_requested(shutdown_rx.clone()))
            .await
            .map_err(|e| e.context("event listener failed"))
    };

    // Runs both until shutdown. If either fails, the other is dropped and the
    // process exits non-zero.
    if let Err(err) = tokio::try_join!(api, ingestion) {
        error!("{err:#}");
        return Err(err);
    }

    info!("Soroban SQL Sync stopped");
    Ok(())
}

async fn shutdown_requested(mut rx: watch::Receiver<bool>) {
    let _ = rx.wait_for(|stop| *stop).await;
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            error!("Cannot listen for Ctrl+C: {e}");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sigterm) => {
                sigterm.recv().await;
            }
            Err(e) => {
                error!("Cannot listen for SIGTERM: {e}");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}
