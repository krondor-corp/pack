//! The `document_chunk` model — one row per embedded chunk of a document.
//!
//! Chunk rows are the output of the embedding pipeline (chunker). They pass
//! through three states:
//!
//! - Live: `archived_at IS NULL` — represents the current chunking of a live doc.
//! - Archived: `archived_at IS NOT NULL` — superseded by a later embed run or
//!   orphaned by an fs_node delete (which also clears `fs_node_id` via SET NULL).
//! - Purged: row deleted by [`DocumentChunk::sweep_archived`].

use chrono::{DateTime, Utc};
use pgvector::Vector;
use uuid::Uuid;

use super::chunking::Chunk;
use crate::db::Database;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct DocumentChunk {
    id: Uuid,
    /// NULL once the source fs_node is deleted (FK SET NULL).
    fs_node_id: Option<Uuid>,
    /// Stable origin reference, survives fs_node deletion.
    source_fs_node_id: Uuid,
    position: i32,
    heading_path: Vec<String>,
    content: String,
    embedding: Vector,
    content_hash: Vec<u8>,
    archived_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

impl DocumentChunk {
    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn fs_node_id(&self) -> Option<Uuid> {
        self.fs_node_id
    }

    pub fn source_fs_node_id(&self) -> Uuid {
        self.source_fs_node_id
    }

    pub fn position(&self) -> i32 {
        self.position
    }

    pub fn heading_path(&self) -> &[String] {
        &self.heading_path
    }

    pub fn content(&self) -> &str {
        &self.content
    }

    pub fn embedding(&self) -> &Vector {
        &self.embedding
    }

    pub fn content_hash(&self) -> &[u8] {
        &self.content_hash
    }

    pub fn archived_at(&self) -> Option<&DateTime<Utc>> {
        self.archived_at.as_ref()
    }

    pub fn created_at(&self) -> &DateTime<Utc> {
        &self.created_at
    }

    pub fn is_archived(&self) -> bool {
        self.archived_at.is_some()
    }
}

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

// --- Reads ---

impl DocumentChunk {
    /// Every chunk (live + archived) of a document, live generations first,
    /// in document order. Feeds the chunk-panel view.
    pub async fn list_for_node(db: &Database, fs_node_id: Uuid) -> Result<Vec<Self>, sqlx::Error> {
        sqlx::query_as(
            "SELECT * FROM document_chunk \
             WHERE fs_node_id = $1 \
             ORDER BY archived_at NULLS FIRST, position",
        )
        .bind(fs_node_id)
        .fetch_all(&**db)
        .await
    }

    /// The live chunk set of a document — what the embed pipeline diffs new
    /// chunkings against (by `content_hash`) to reuse embeddings.
    pub async fn live_for_node(db: &Database, fs_node_id: Uuid) -> Result<Vec<Self>, sqlx::Error> {
        sqlx::query_as(
            "SELECT * FROM document_chunk \
             WHERE fs_node_id = $1 AND archived_at IS NULL",
        )
        .bind(fs_node_id)
        .fetch_all(&**db)
        .await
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
}

// --- Writes (embed pipeline) ---

impl DocumentChunk {
    /// Soft-archive every live chunk of a document. Takes any executor so the
    /// embed pipeline can run it inside its replace-transaction.
    pub async fn archive_for_node<'e>(
        ex: impl sqlx::PgExecutor<'e>,
        fs_node_id: Uuid,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE document_chunk SET archived_at = NOW() \
             WHERE fs_node_id = $1 AND archived_at IS NULL",
        )
        .bind(fs_node_id)
        .execute(ex)
        .await?;
        Ok(())
    }

    /// Soft-archive the live chunks of the document at `path` (by fs_node
    /// subquery) — the rm cascade for a single document.
    pub async fn archive_by_path<'e>(
        ex: impl sqlx::PgExecutor<'e>,
        user_id: Uuid,
        path: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE document_chunk SET archived_at = NOW() \
             WHERE fs_node_id = ( \
                 SELECT id FROM fs_node WHERE user_id = $1 AND path = $2 \
             ) AND archived_at IS NULL",
        )
        .bind(user_id)
        .bind(path)
        .execute(ex)
        .await?;
        Ok(())
    }

    /// Soft-archive live chunks for a whole subtree (`path` itself plus every
    /// node matching `like_pattern`) — the recursive-rm cascade. The caller
    /// supplies the LIKE pattern with metacharacters already escaped.
    pub async fn archive_by_path_prefix<'e>(
        ex: impl sqlx::PgExecutor<'e>,
        user_id: Uuid,
        path: &str,
        like_pattern: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE document_chunk SET archived_at = NOW() \
             WHERE fs_node_id IN ( \
                 SELECT id FROM fs_node \
                 WHERE user_id = $1 AND (path = $2 OR path LIKE $3) \
             ) AND archived_at IS NULL",
        )
        .bind(user_id)
        .bind(path)
        .bind(like_pattern)
        .execute(ex)
        .await?;
        Ok(())
    }

    /// Insert a freshly-embedded chunk.
    pub async fn insert_fresh<'e>(
        ex: impl sqlx::PgExecutor<'e>,
        fs_node_id: Uuid,
        chunk: &Chunk,
        content_hash: &[u8],
        vector: &[f32],
    ) -> Result<(), sqlx::Error> {
        let embedding = Vector::from(vector.to_vec());
        sqlx::query(
            "INSERT INTO document_chunk \
             (fs_node_id, source_fs_node_id, position, heading_path, content, embedding, content_hash) \
             VALUES ($1, $1, $2, $3, $4, $5, $6)",
        )
        .bind(fs_node_id)
        .bind(chunk.position as i32)
        .bind(&chunk.heading_path)
        .bind(&chunk.content)
        .bind(embedding)
        .bind(content_hash)
        .execute(ex)
        .await?;
        Ok(())
    }

    /// Re-insert a chunk whose content hash matched a prior generation,
    /// carrying its embedding and original `created_at` forward.
    pub async fn insert_reused<'e>(
        ex: impl sqlx::PgExecutor<'e>,
        fs_node_id: Uuid,
        chunk: &Chunk,
        content_hash: &[u8],
        embedding: &Vector,
        created_at: DateTime<Utc>,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO document_chunk \
             (fs_node_id, source_fs_node_id, position, heading_path, content, embedding, content_hash, created_at) \
             VALUES ($1, $1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(fs_node_id)
        .bind(chunk.position as i32)
        .bind(&chunk.heading_path)
        .bind(&chunk.content)
        .bind(embedding)
        .bind(content_hash)
        .bind(created_at)
        .execute(ex)
        .await?;
        Ok(())
    }
}

// --- Maintenance sweeps (chunk_cleanup service) ---

impl DocumentChunk {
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
    /// single `archived_at` timestamp — i.e. the output of one chunker
    /// re-embed pass. Aggressive editing can pile up many generations between
    /// hourly sweeps; this bounds the per-node archive depth regardless of age.
    ///
    /// Only applies to chunks with a live `fs_node_id`. Orphans (fs_node
    /// deleted) are handled by [`Self::sweep_orphaned`], which bounds them by
    /// age instead.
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
    /// Orphans are created when the source fs_node is deleted — the FK
    /// switches to SET NULL, leaving an archived row with `source_fs_node_id`
    /// remembering origin. These can't be restored in-place (the fs_node is
    /// gone), so they warrant a shorter retention than superseded-by-re-embed
    /// rows.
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
}
