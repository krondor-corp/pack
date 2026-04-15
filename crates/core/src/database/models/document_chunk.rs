//! Maintenance helpers for the `document_chunk` table.
//!
//! Chunk rows are the output of the embedding pipeline (chunker). They pass
//! through three states:
//!
//! - Live: `archived_at IS NULL` — represents the current chunking of a live doc.
//! - Archived: `archived_at IS NOT NULL` — superseded by a later embed run or
//!   orphaned by an fs_node delete (which also clears `fs_node_id` via SET NULL).
//! - Purged: row deleted by [`sweep_archived`].

use chrono::{DateTime, Utc};

use crate::database::Database;

/// Row counts by lifecycle state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChunkCounts {
    /// `archived_at IS NULL`.
    pub live: i64,
    /// `archived_at IS NOT NULL` and `fs_node_id IS NOT NULL`
    /// — superseded by a later embed but source doc still exists.
    pub archived: i64,
    /// `archived_at IS NOT NULL` and `fs_node_id IS NULL`
    /// — source fs_node has been deleted; `source_fs_node_id` still points
    /// at the original node.
    pub orphaned: i64,
}

/// Return live / archived / orphaned counts across the whole table.
pub async fn count(db: &Database) -> Result<ChunkCounts, sqlx::Error> {
    let row: (i64, i64, i64) = sqlx::query_as(
        "SELECT \
           COUNT(*) FILTER (WHERE archived_at IS NULL), \
           COUNT(*) FILTER (WHERE archived_at IS NOT NULL AND fs_node_id IS NOT NULL), \
           COUNT(*) FILTER (WHERE archived_at IS NOT NULL AND fs_node_id IS NULL) \
         FROM document_chunk",
    )
    .fetch_one(&**db)
    .await?;
    Ok(ChunkCounts {
        live: row.0,
        archived: row.1,
        orphaned: row.2,
    })
}

/// Hard-delete chunks whose `archived_at` is older than `cutoff`.
///
/// Returns the number of rows removed. Call this periodically from a
/// background service — the live-chunks index is partial on
/// `archived_at IS NULL` so archived rows don't hurt read paths, but the
/// table still grows without an explicit sweep.
pub async fn sweep_archived(db: &Database, cutoff: DateTime<Utc>) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "DELETE FROM document_chunk \
         WHERE archived_at IS NOT NULL AND archived_at < $1",
    )
    .bind(cutoff)
    .execute(&**db)
    .await?;
    Ok(result.rows_affected())
}

/// Hard-delete archived generations per fs_node beyond the most-recent
/// `keep` of them. An archive generation is the set of chunks sharing a
/// single `archived_at` timestamp — i.e. the output of one chunker re-embed
/// pass. Aggressive editing can pile up many generations between hourly
/// sweeps; this bounds the per-node archive depth regardless of age.
///
/// Only applies to chunks with a live `fs_node_id`. Orphans (fs_node deleted)
/// are handled by [`sweep_orphaned`], which bounds them by age instead.
///
/// Returns the number of rows removed.
pub async fn prune_fs_node_history(db: &Database, keep: i64) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "DELETE FROM document_chunk \
         WHERE id IN ( \
             SELECT id FROM ( \
                 SELECT id, DENSE_RANK() OVER ( \
                     PARTITION BY fs_node_id \
                     ORDER BY archived_at DESC \
                 ) AS rnk \
                 FROM document_chunk \
                 WHERE archived_at IS NOT NULL AND fs_node_id IS NOT NULL \
             ) ranked \
             WHERE rnk > $1 \
         )",
    )
    .bind(keep)
    .execute(&**db)
    .await?;
    Ok(result.rows_affected())
}

/// Hard-delete orphaned chunks (`fs_node_id IS NULL`) older than `cutoff`.
///
/// Orphans are created when the source fs_node is deleted — the FK switches
/// to SET NULL, leaving an archived row with `source_fs_node_id` remembering
/// origin. These can't be restored in-place (the fs_node is gone), so they
/// warrant a shorter retention than superseded-by-re-embed rows.
pub async fn sweep_orphaned(db: &Database, cutoff: DateTime<Utc>) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "DELETE FROM document_chunk \
         WHERE fs_node_id IS NULL AND archived_at IS NOT NULL AND archived_at < $1",
    )
    .bind(cutoff)
    .execute(&**db)
    .await?;
    Ok(result.rows_affected())
}
