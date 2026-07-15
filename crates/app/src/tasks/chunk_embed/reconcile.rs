//! Reconcile: re-enqueue chunking for documents whose live chunks are
//! missing or older than their last edit.
//!
//! The producer's 30s debounce holds pending index work **in-process** — a
//! restart (every rolling deploy!) silently drops it, leaving the document
//! unsearchable until its next edit. This sweep runs at worker boot and on
//! an interval, so lost enqueues (and any historic failures, e.g. the
//! empty-embeddings-key era) heal themselves. Content-hash reuse in the
//! embed task makes spurious re-enqueues cheap.

use uuid::Uuid;

use super::ChunkAndEmbedTask;
use crate::db::Database;
use crate::tasks::Task;

/// Enqueue a chunk+embed for every document that needs one. Returns how many
/// were enqueued.
pub async fn reconcile_stale(db: &Database) -> Result<u32, anyhow::Error> {
    let stale: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT fn.id FROM fs_node fn \
         WHERE fn.type = 'document' \
           AND fn.content IS NOT NULL \
           AND NOT EXISTS ( \
               SELECT 1 FROM document_chunk dc \
               WHERE dc.fs_node_id = fn.id \
                 AND dc.archived_at IS NULL \
                 AND dc.created_at >= fn.updated_at \
           )",
    )
    .fetch_all(&**db)
    .await?;

    let count = stale.len() as u32;
    for (id,) in stale {
        (ChunkAndEmbedTask { fs_node_id: id }).push(db).await?;
    }
    Ok(count)
}
