//! The index drain: a timer that runs [`crate::fs::index::drain`].
//!
//! Every tick reads the text and embedding backlogs and brings pending
//! documents up to date. The backlogs are partial indexes on `fs_node`, so a
//! restart loses nothing: whatever was pending still is.

use std::time::Duration;

use tokio::sync::watch;

use crate::fs::index::{self, DrainConfig};
use crate::runtime;
use crate::state::AppState;

const TICK: Duration = Duration::from_secs(10);

/// Session-level advisory lock key, so overlapping processes (the old and
/// new containers of a rolling deploy) don't both pay for the same
/// embeddings. The guarded stamps make a double run safe; this makes it
/// cheap.
const DRAIN_LOCK_KEY: i64 = 0x0070_6163_6b64_726e; // "packdrn"

pub struct IndexDrainService;

#[async_trait::async_trait]
impl runtime::Service for IndexDrainService {
    type State = AppState;

    async fn run(state: Self::State, mut shutdown_rx: watch::Receiver<()>) {
        let config = DrainConfig::default();
        tracing::info!(
            tick_secs = TICK.as_secs(),
            quiet_secs = config.quiet.as_secs(),
            page_size = config.page_size,
            "index drain started"
        );

        match index::requeue_model_mismatch(&state.database, state.ai.embedder.model()).await {
            Ok(0) => {}
            Ok(n) => tracing::info!(
                count = n,
                "index drain: re-queued documents embedded with another model"
            ),
            Err(e) => tracing::warn!(error = %e, "index drain: model check failed"),
        }

        let mut ticker = tokio::time::interval(TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                _ = ticker.tick() => run_once(&state, config).await,
                _ = shutdown_rx.changed() => {
                    tracing::info!("index drain shutting down");
                    return;
                }
            }
        }
    }
}

async fn run_once(state: &AppState, config: DrainConfig) {
    // The advisory lock belongs to a session, so hold one connection for the
    // whole run and release on the same one.
    let mut lock_conn = match state.database.acquire().await {
        Ok(conn) => conn,
        Err(e) => {
            tracing::warn!(error = %e, "index drain: no connection");
            return;
        }
    };

    let locked: Result<bool, sqlx::Error> = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(DRAIN_LOCK_KEY)
        .fetch_one(&mut *lock_conn)
        .await;
    match locked {
        Ok(true) => {}
        Ok(false) => return,
        Err(e) => {
            tracing::warn!(error = %e, "index drain: lock failed");
            return;
        }
    }

    match index::drain(&state.database, &state.ai, config).await {
        Ok(summary) if summary.is_empty() => {}
        Ok(summary) => tracing::info!(
            indexed = summary.indexed,
            embedded = summary.embedded,
            embed_failed = summary.embed_failed,
            skipped = summary.skipped,
            "index drain run complete"
        ),
        Err(e) => tracing::error!(error = %e, "index drain run failed"),
    }

    if let Err(e) = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(DRAIN_LOCK_KEY)
        .execute(&mut *lock_conn)
        .await
    {
        tracing::warn!(error = %e, "index drain: unlock failed");
    }
}
