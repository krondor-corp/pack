pub mod chunk_cleanup;
pub mod chunk_embed;
pub mod keepalive;

use std::sync::Arc;
use std::time::Duration;

use apalis::prelude::*;
use dashmap::DashMap;
use serde::{de::DeserializeOwned, Serialize};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::ai_ml::Ai;
use crate::db::Database;
use crate::events::EventBus;
use crate::runtime;
use crate::state::AppState;

pub use chunk_embed::ChunkAndEmbedTask;
pub use keepalive::KeepalivePingTask;

/// Dependencies handed to each task's registrar.
#[derive(Clone)]
pub struct TaskContext {
    pub db: Database,
    pub events: EventBus,
    pub ai: Ai,
    pub state: AppState,
}

/// Trait for self-registering background task types.
///
/// Each task type declares its own worker name, registration, and push logic.
/// The `TaskWorker` chains `T::register(monitor, &ctx)` for each task type,
/// and callers push via `TaskProducer::push(task)`.
///
/// Apalis stores all task types in the same Jobs table, distinguished by
/// `job_type` (the Rust type name). Each task type gets its own
/// `PostgresStorage<T>` and named worker — no additional migrations needed.
pub trait Task: Serialize + DeserializeOwned + Send + Sync + 'static {
    /// Worker name for logging/monitoring.
    const WORKER_NAME: &'static str;

    /// Register this task's worker with the monitor.
    fn register(monitor: Monitor, ctx: &TaskContext) -> Monitor;

    /// The id this process registers its worker under.
    ///
    /// Must be unique per process, not just per task type: apalis registers
    /// workers by id in `apalis.workers` and guards the row with a
    /// session-level advisory lock, so two live instances sharing an id — the
    /// overlapping old+new containers of every rolling deploy — collide with
    /// `WORKER_ALREADY_EXISTS` and the newcomer's worker dies at boot.
    fn worker_id() -> String {
        use std::sync::OnceLock;
        static SUFFIX: OnceLock<String> = OnceLock::new();
        let suffix = SUFFIX.get_or_init(|| Uuid::new_v4().simple().to_string()[..8].to_string());
        format!("{}-{}", Self::WORKER_NAME, suffix)
    }

    /// Push this task onto the queue.
    fn push(
        self,
        db: &Database,
    ) -> impl std::future::Future<Output = Result<(), anyhow::Error>> + Send;
}

const CHUNK_EMBED_DEBOUNCE: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct TaskProducer {
    db: Database,
    chunk_embed_debounce: Arc<DashMap<Uuid, JoinHandle<()>>>,
}

impl TaskProducer {
    pub fn new(db: Database) -> Self {
        Self {
            db,
            chunk_embed_debounce: Arc::new(DashMap::new()),
        }
    }

    pub async fn push<T: Task>(&self, task: T) -> Result<(), anyhow::Error> {
        task.push(&self.db).await
    }

    /// Schedule a `ChunkAndEmbedTask` for `fs_node_id` after a 30s quiet period.
    /// If called again for the same id before the timer fires, the previous
    /// timer is cancelled and the countdown restarts. This coalesces rapid
    /// edits into a single embed run.
    pub fn enqueue_chunk_embed(&self, fs_node_id: Uuid) {
        if let Some((_, prev)) = self.chunk_embed_debounce.remove(&fs_node_id) {
            prev.abort();
        }

        let db = self.db.clone();
        let map = self.chunk_embed_debounce.clone();
        let handle = tokio::spawn(async move {
            tokio::time::sleep(CHUNK_EMBED_DEBOUNCE).await;
            let task = ChunkAndEmbedTask::new(fs_node_id);
            match task.push(&db).await {
                Ok(()) => {
                    tracing::debug!(%fs_node_id, "chunk_embed task enqueued");
                }
                Err(e) => {
                    tracing::error!(%fs_node_id, error = %e, "failed to enqueue chunk_embed");
                }
            }
            map.remove(&fs_node_id);
        });

        self.chunk_embed_debounce.insert(fs_node_id, handle);
    }
}

pub struct TaskWorker;

#[async_trait::async_trait]
impl runtime::Service for TaskWorker {
    type State = AppState;

    async fn run(state: Self::State, shutdown_rx: watch::Receiver<()>) {
        let ctx = TaskContext {
            db: state.database.clone(),
            events: state.events.clone(),
            ai: state.ai.clone(),
            state: state.clone(),
        };

        // Stale `apalis.workers` rows are cleared pre-boot by
        // `bin/db.sh reset-workers` (wired into `make dev`). Single source of
        // truth in shell — keeping an in-process sweep here invites drift and
        // fails on the `apalis.jobs.lock_by` FK anyway when jobs were in
        // flight at kill time.

        let monitor = Monitor::new();
        let monitor = ChunkAndEmbedTask::register(monitor, &ctx);
        let monitor = KeepalivePingTask::register(monitor, &ctx);
        let monitor = monitor.on_event(|wctx, event| {
            use apalis::prelude::Event;
            let name = wctx.name();
            match event {
                Event::Start => tracing::info!(worker = %name, "task worker started"),
                Event::Stop => tracing::warn!(
                    worker = %name,
                    "task worker stopped — it won't process further jobs until restart"
                ),
                Event::Error(err) => {
                    tracing::error!(worker = %name, error = %err, "task worker error")
                }
                Event::Success => tracing::debug!(worker = %name, "task succeeded"),
                Event::Idle | Event::HeartBeat => {}
                Event::Custom(_) => tracing::debug!(worker = %name, "task worker custom event"),
            }
        });

        tracing::info!("task workers registered: chunk_embed, keepalive_ping");

        // Chunk reconcile — at boot and every 10 minutes, re-enqueue any
        // document whose live chunks are missing or older than its last
        // edit. The producer's debounce is in-process; a rolling deploy in
        // the window drops the pending enqueue and the doc silently stays
        // unindexed (and therefore unsearchable) — this heals it.
        let reconcile_db = state.database.clone();
        let mut reconcile_shutdown = shutdown_rx.clone();
        let reconcile_handle = tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(600));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = interval.tick() => {
                        match chunk_embed::reconcile_stale(&reconcile_db).await {
                            Ok(0) => {}
                            Ok(n) => tracing::info!(count = n, "chunk reconcile enqueued stale documents"),
                            Err(e) => tracing::warn!(error = %e, "chunk reconcile failed"),
                        }
                    }
                    _ = reconcile_shutdown.changed() => break,
                }
            }
        });

        // Keepalive pusher — push a no-op ping every 60s so the Postgres
        // poll-fetcher's exponential backoff (capped at 5min in rc.6) never
        // climbs. Without this, first-job-after-idle latency was observed
        // at 44min. See tasks/keepalive/task.rs for context.
        let keepalive_db = state.database.clone();
        let mut keepalive_shutdown = shutdown_rx.clone();
        let keepalive_handle = tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(60));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = interval.tick() => {
                        if let Err(e) = KeepalivePingTask.push(&keepalive_db).await {
                            tracing::warn!(error = %e, "keepalive ping push failed");
                        }
                    }
                    _ = keepalive_shutdown.changed() => break,
                }
            }
        });

        // Graceful shutdown: hand the runtime's `watch` receiver to apalis as
        // a signal future. `run_with_signal` returns once either (a) the
        // signal fires and all workers drain within `shutdown_timeout`, or
        // (b) all workers complete on their own. The timeout keeps us well
        // under the runtime's 30s force-exit watchdog.
        let mut signal_rx = shutdown_rx.clone();
        let signal = async move {
            let _ = signal_rx.changed().await;
            tracing::info!("shutting down task workers");
            Ok::<(), std::io::Error>(())
        };
        let monitor = monitor.shutdown_timeout(Duration::from_secs(5));
        match monitor.run_with_signal(signal).await {
            Ok(()) => {}
            Err(e) => tracing::error!(error = %e, "task monitor returned error"),
        }
        keepalive_handle.abort();
        let _ = keepalive_handle.await;
        reconcile_handle.abort();
        let _ = reconcile_handle.await;
    }
}
