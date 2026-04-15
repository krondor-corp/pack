//! `KeepalivePingTask` — no-op Apalis job pushed on a fixed cadence to keep
//! the Postgres poll-fetcher's backoff near zero.
//!
//! Why this exists: `apalis-postgres 1.0.0-rc.6`'s `PgPollFetcher` hardcodes
//! an exponential backoff starting at 1s and doubling to a 5-minute cap.
//! After a long idle window, pickup latency for the first real job can run
//! to minutes — observed 44min in one cold-start reproduction. The backoff
//! only resets when the fetcher's SQL query returns a non-empty row set.
//!
//! Pushing a trivial task every 60s guarantees the fetcher finds work on
//! every cycle, keeping `current_backoff` pinned at 1s. Real chat/embed
//! jobs are then picked up within a second rather than after a multi-minute
//! wait. The INSERT also fires `NOTIFY "apalis::job::insert"`, so any live
//! lazy-listener wakes immediately too.
//!
//! The task itself does nothing — the side-effect we care about is the row
//! insertion and its NOTIFY.

use apalis::prelude::*;
use apalis_postgres::PostgresStorage;
use serde::{Deserialize, Serialize};

use crate::database::Database;
use crate::tasks::{Task, TaskContext};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct KeepalivePingTask;

impl Task for KeepalivePingTask {
    const WORKER_NAME: &'static str = "keepalive_ping";

    fn register(monitor: Monitor, ctx: &TaskContext) -> Monitor {
        let pool = (*ctx.db).clone();
        monitor.register(move |_| {
            let storage: PostgresStorage<KeepalivePingTask> = PostgresStorage::new(&pool);
            WorkerBuilder::new(Self::WORKER_NAME)
                .backend(storage)
                .build(run)
        })
    }

    async fn push(self, db: &Database) -> Result<(), anyhow::Error> {
        let mut storage: PostgresStorage<KeepalivePingTask> = PostgresStorage::new(db);
        storage.push(self).await?;
        Ok(())
    }
}

async fn run(_task: KeepalivePingTask) {
    tracing::trace!("keepalive ping consumed");
}
