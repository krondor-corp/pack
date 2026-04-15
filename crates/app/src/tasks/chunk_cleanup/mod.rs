//! Periodic sweep of archived `document_chunk` rows.
//!
//! Chunks are soft-archived on every rebuild (chunker) and on fs_node delete
//! (cleanup). Without a sweep the table grows linearly with edit volume. This
//! service runs hourly and hard-deletes any row whose `archived_at` predates
//! the retention window.

use std::time::Duration;

use chrono::Utc;
use tokio::sync::watch;

use pack_core::database::models::document_chunk;
use pack_core::database::Database;

use crate::runtime;
use crate::state::AppState;

const SWEEP_INTERVAL: Duration = Duration::from_secs(60 * 60);
const RETENTION_DAYS: i64 = 7;
const ORPHAN_RETENTION_HOURS: i64 = 24;
/// Max archived generations to keep per fs_node. Caps storage for hot
/// documents edited dozens of times between the age-based sweeps.
const HISTORY_KEEP_PER_NODE: i64 = 5;

pub struct ChunkCleanupService;

#[async_trait::async_trait]
impl runtime::Service for ChunkCleanupService {
    type State = AppState;

    async fn run(state: Self::State, mut shutdown_rx: watch::Receiver<()>) {
        let mut ticker = tokio::time::interval(SWEEP_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        tracing::info!(
            retention_days = RETENTION_DAYS,
            orphan_retention_hours = ORPHAN_RETENTION_HOURS,
            history_keep_per_node = HISTORY_KEEP_PER_NODE,
            interval_secs = SWEEP_INTERVAL.as_secs(),
            "chunk cleanup service started"
        );

        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    run_sweep(&state.database).await;
                }
                _ = shutdown_rx.changed() => {
                    tracing::info!("chunk cleanup service shutting down");
                    return;
                }
            }
        }
    }
}

async fn run_sweep(db: &Database) {
    let now = Utc::now();
    let archived_cutoff = now - chrono::Duration::days(RETENTION_DAYS);
    let orphan_cutoff = now - chrono::Duration::hours(ORPHAN_RETENTION_HOURS);

    let before = match document_chunk::count(db).await {
        Ok(c) => Some(c),
        Err(e) => {
            tracing::warn!(error = %e, "chunk cleanup: failed to read pre-sweep counts");
            None
        }
    };

    let removed_history =
        match document_chunk::prune_fs_node_history(db, HISTORY_KEEP_PER_NODE).await {
            Ok(n) => n,
            Err(e) => {
                tracing::error!(error = %e, "chunk cleanup: history prune failed");
                0
            }
        };

    let removed_orphans = match document_chunk::sweep_orphaned(db, orphan_cutoff).await {
        Ok(n) => n,
        Err(e) => {
            tracing::error!(error = %e, "chunk cleanup: orphan sweep failed");
            0
        }
    };

    let removed_archived = match document_chunk::sweep_archived(db, archived_cutoff).await {
        Ok(n) => n,
        Err(e) => {
            tracing::error!(error = %e, "chunk cleanup: archived sweep failed");
            0
        }
    };

    let removed = removed_history + removed_orphans + removed_archived;

    match (before, document_chunk::count(db).await) {
        (Some(before), Ok(after)) => tracing::info!(
            removed,
            removed_history,
            removed_orphans,
            removed_archived,
            live = after.live,
            archived = after.archived,
            orphaned = after.orphaned,
            freed_superseded = before.archived - after.archived,
            freed_orphaned = before.orphaned - after.orphaned,
            "chunk cleanup sweep complete"
        ),
        _ => tracing::info!(
            removed,
            removed_history,
            removed_orphans,
            removed_archived,
            "chunk cleanup sweep complete (counts unavailable)"
        ),
    }
}
