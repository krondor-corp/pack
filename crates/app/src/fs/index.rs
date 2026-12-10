//! The document indexer: keeps `document_chunk` in step with `fs_node`.
//!
//! Nothing on a write path enqueues work. A write changes `content`, Postgres
//! recomputes the row's `source_version`, and the document is in the text
//! backlog by definition (`indexed_source_version` differs from
//! `source_version`). [`drain`] reads the backlogs and brings each document
//! up to date in two separate steps:
//!
//! 1. **Text.** Re-cut the document into chunks and replace its live
//!    generation, without vectors. Needs no provider, so new text is
//!    keyword-searchable even when embedding is down.
//! 2. **Vectors.** Embed the whole live generation together and write the
//!    vectors onto it.
//!
//! Each step's first write is a guarded stamp on the `fs_node` row: it lands
//! only if the row still holds the versions the step loaded. A step that
//! loses a race to an edit or to another drain writes nothing.

use std::time::Duration;

use chrono::{DateTime, Utc};
use pgvector::Vector;
use uuid::Uuid;

use crate::ai_ml::Ai;
use crate::db::Database;
use crate::fs::document::chunking::chunk_markdown;
use crate::fs::document::DocumentChunk;

/// How a drain run pages through the backlogs.
#[derive(Debug, Clone, Copy)]
pub struct DrainConfig {
    /// Leave a document alone until it has gone this long without a change,
    /// so a burst of typing is indexed once.
    pub quiet: Duration,
    pub page_size: i64,
    /// Pages read per backlog per run. A larger backlog is worked through
    /// over successive runs.
    pub max_pages: usize,
}

impl Default for DrainConfig {
    fn default() -> Self {
        Self {
            quiet: Duration::from_secs(30),
            page_size: 50,
            max_pages: 20,
        }
    }
}

/// What one drain run did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DrainSummary {
    /// Documents whose live generation was replaced or confirmed.
    pub indexed: usize,
    /// Documents whose vectors were written.
    pub embedded: usize,
    /// Documents whose embedding failed and was scheduled for retry.
    pub embed_failed: usize,
    /// Steps that lost a race and wrote nothing.
    pub skipped: usize,
}

impl DrainSummary {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A document as the text step loaded it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PendingText {
    pub id: Uuid,
    pub content: Option<String>,
    pub source_version: String,
    pub indexed_source_version: Option<String>,
    pub embedded_source_version: Option<String>,
}

/// A document as the vector step loaded it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PendingEmbedding {
    pub id: Uuid,
    pub indexed_source_version: String,
    pub embedded_source_version: Option<String>,
}

/// The result of one step on one document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The step's writes landed.
    Written,
    /// The row moved on since it was loaded; nothing was written.
    LostRace,
    /// The embedding provider failed; the failure was recorded on the row.
    EmbedFailed,
}

/// Run one pass over both backlogs: text first, then vectors.
pub async fn drain(
    db: &Database,
    ai: &Ai,
    config: DrainConfig,
) -> Result<DrainSummary, sqlx::Error> {
    let mut summary = DrainSummary::default();

    let mut after: Option<Uuid> = None;
    for _ in 0..config.max_pages {
        let page = text_backlog(db, config, after).await?;
        let short = (page.len() as i64) < config.page_size;
        for pending in page {
            after = Some(pending.id);
            match index_text(db, &pending).await? {
                Outcome::Written => summary.indexed += 1,
                _ => summary.skipped += 1,
            }
        }
        if short {
            break;
        }
    }

    let mut after: Option<Uuid> = None;
    for _ in 0..config.max_pages {
        let page = embedding_backlog(db, config, after).await?;
        let short = (page.len() as i64) < config.page_size;
        for pending in page {
            after = Some(pending.id);
            match embed_generation(db, ai, &pending).await? {
                Outcome::Written => summary.embedded += 1,
                Outcome::EmbedFailed => summary.embed_failed += 1,
                Outcome::LostRace => summary.skipped += 1,
            }
        }
        if short {
            break;
        }
    }

    Ok(summary)
}

async fn text_backlog(
    db: &Database,
    config: DrainConfig,
    after: Option<Uuid>,
) -> Result<Vec<PendingText>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, content, source_version, indexed_source_version, embedded_source_version \
         FROM fs_node \
         WHERE archived_at IS NULL \
           AND indexed_source_version IS DISTINCT FROM source_version \
           AND updated_at <= NOW() - make_interval(secs => $1) \
           AND ($2::uuid IS NULL OR id > $2) \
         ORDER BY id \
         LIMIT $3",
    )
    .bind(config.quiet.as_secs_f64())
    .bind(after)
    .bind(config.page_size)
    .fetch_all(&**db)
    .await
}

async fn embedding_backlog(
    db: &Database,
    config: DrainConfig,
    after: Option<Uuid>,
) -> Result<Vec<PendingEmbedding>, sqlx::Error> {
    // Only documents whose text is current: vectors for a generation that is
    // about to be replaced would be thrown away.
    sqlx::query_as(
        "SELECT id, indexed_source_version, embedded_source_version \
         FROM fs_node \
         WHERE archived_at IS NULL \
           AND embedded_source_version IS DISTINCT FROM indexed_source_version \
           AND indexed_source_version IS NOT DISTINCT FROM source_version \
           AND indexed_source_version IS NOT NULL \
           AND (embed_retry_at IS NULL OR embed_retry_at <= NOW()) \
           AND ($1::uuid IS NULL OR id > $1) \
         ORDER BY id \
         LIMIT $2",
    )
    .bind(after)
    .bind(config.page_size)
    .fetch_all(&**db)
    .await
}

/// Load one document for the text step, whether or not it is pending.
/// `None` when the id is not a document.
pub async fn load_text(db: &Database, id: Uuid) -> Result<Option<PendingText>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, content, source_version, indexed_source_version, embedded_source_version \
         FROM fs_node WHERE id = $1 AND source_version IS NOT NULL",
    )
    .bind(id)
    .fetch_optional(&**db)
    .await
}

/// Load one document for the vector step. `None` when the id is not a
/// document or has never been through the text step.
pub async fn load_embedding(
    db: &Database,
    id: Uuid,
) -> Result<Option<PendingEmbedding>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, indexed_source_version, embedded_source_version \
         FROM fs_node WHERE id = $1 AND indexed_source_version IS NOT NULL",
    )
    .bind(id)
    .fetch_optional(&**db)
    .await
}

/// The text step for one document, in one transaction.
///
/// Stamps `indexed_source_version` under a guard, then replaces the live
/// generation if the new chunks differ from it. A document that chunks to
/// nothing has its generation retired and both pointers stamped, so it
/// leaves both backlogs until its content changes.
pub async fn index_text(db: &Database, pending: &PendingText) -> Result<Outcome, sqlx::Error> {
    let chunks = chunk_markdown(pending.content.as_deref().unwrap_or(""));

    let mut tx = db.begin().await?;

    let live: Vec<(i32, Vec<String>, String, bool)> = sqlx::query_as(
        "SELECT position, heading_path, content, embedding IS NOT NULL \
         FROM document_chunk \
         WHERE fs_node_id = $1 AND archived_at IS NULL \
         ORDER BY position",
    )
    .bind(pending.id)
    .fetch_all(&mut *tx)
    .await?;

    let identical = live.len() == chunks.len()
        && live.iter().zip(&chunks).all(|(row, chunk)| {
            row.0 == chunk.position as i32 && row.1 == chunk.heading_path && row.2 == chunk.content
        });

    // The vectors already on the generation still describe it when the
    // chunks are unchanged and the vector pointer was current for them.
    let vectors_current = pending.indexed_source_version.is_some()
        && pending.embedded_source_version == pending.indexed_source_version
        && live.iter().all(|row| row.3);
    let advance_vector = chunks.is_empty() || (identical && vectors_current);

    // The guarded stamp runs first, so a lost race never leaves a
    // half-replaced generation.
    let stamped = sqlx::query(
        "UPDATE fs_node SET \
             indexed_source_version = $2, \
             indexed_at = NOW(), \
             embedded_source_version = CASE WHEN $4 THEN $2 END, \
             embedded_at = CASE WHEN $4 THEN NOW() ELSE embedded_at END, \
             embed_error = NULL, \
             embed_attempts = 0, \
             embed_retry_at = NULL \
         WHERE id = $1 \
           AND archived_at IS NULL \
           AND source_version = $2 \
           AND indexed_source_version IS NOT DISTINCT FROM $3",
    )
    .bind(pending.id)
    .bind(&pending.source_version)
    .bind(&pending.indexed_source_version)
    .bind(advance_vector)
    .execute(&mut *tx)
    .await?;

    if stamped.rows_affected() == 0 {
        tx.rollback().await?;
        return Ok(Outcome::LostRace);
    }

    if !identical {
        DocumentChunk::archive_for_node(&mut *tx, pending.id).await?;
        for chunk in &chunks {
            DocumentChunk::insert_text(&mut *tx, pending.id, chunk).await?;
        }
    }

    tx.commit().await?;
    Ok(Outcome::Written)
}

/// The vector step for one document: embed its whole live generation
/// together, then write the vectors under a guarded stamp.
///
/// A provider failure is recorded on the row with a retry time and reported
/// as [`Outcome::EmbedFailed`]; the document's text stays searchable.
pub async fn embed_generation(
    db: &Database,
    ai: &Ai,
    pending: &PendingEmbedding,
) -> Result<Outcome, sqlx::Error> {
    let live: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, content FROM document_chunk \
         WHERE fs_node_id = $1 AND archived_at IS NULL \
         ORDER BY position",
    )
    .bind(pending.id)
    .fetch_all(&**db)
    .await?;

    let texts: Vec<String> = live.iter().map(|(_, content)| content.clone()).collect();
    let vectors = match ai.embedder.embed_document(&texts).await {
        Ok(vectors) if vectors.len() == live.len() => vectors,
        Ok(vectors) => {
            let message = format!("expected {} vectors, got {}", live.len(), vectors.len());
            record_embed_failure(db, pending, &message, false).await?;
            return Ok(Outcome::EmbedFailed);
        }
        Err(e) => {
            tracing::warn!(fs_node_id = %pending.id, error = %e, "embedding failed");
            record_embed_failure(db, pending, &e.to_string(), e.is_retryable()).await?;
            return Ok(Outcome::EmbedFailed);
        }
    };

    let mut tx = db.begin().await?;

    let stamped = sqlx::query(
        "UPDATE fs_node SET \
             embedded_source_version = $2, \
             embedded_at = NOW(), \
             embed_error = NULL, \
             embed_attempts = 0, \
             embed_retry_at = NULL \
         WHERE id = $1 \
           AND archived_at IS NULL \
           AND indexed_source_version = $2 \
           AND embedded_source_version IS NOT DISTINCT FROM $3",
    )
    .bind(pending.id)
    .bind(&pending.indexed_source_version)
    .bind(&pending.embedded_source_version)
    .execute(&mut *tx)
    .await?;

    if stamped.rows_affected() == 0 {
        tx.rollback().await?;
        return Ok(Outcome::LostRace);
    }

    let model = ai.embedder.model();
    for ((chunk_id, _), vector) in live.iter().zip(vectors) {
        sqlx::query(
            "UPDATE document_chunk SET embedding = $2, embedding_model = $3, embedded_at = NOW() \
             WHERE id = $1 AND archived_at IS NULL",
        )
        .bind(chunk_id)
        .bind(Vector::from(vector))
        .bind(model)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(Outcome::Written)
}

/// Record a failed embedding on the row. A retryable failure backs off
/// (30s doubling, capped at an hour); one that retrying cannot fix waits
/// until the document's content changes, which clears it in the text step.
async fn record_embed_failure(
    db: &Database,
    pending: &PendingEmbedding,
    message: &str,
    retryable: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE fs_node SET \
             embed_error = $2, \
             embed_retry_at = CASE WHEN $3 \
                 THEN NOW() + make_interval(secs => LEAST(30 * power(2, embed_attempts), 3600)) \
                 ELSE 'infinity'::timestamptz END, \
             embed_attempts = embed_attempts + 1 \
         WHERE id = $1 AND indexed_source_version = $4",
    )
    .bind(pending.id)
    .bind(message)
    .bind(retryable)
    .bind(&pending.indexed_source_version)
    .execute(&**db)
    .await?;
    Ok(())
}

/// Put every document whose live vectors came from another model back in
/// the embedding backlog. Run at startup, so a model change re-embeds the
/// corpus without re-cutting it. Returns how many documents were re-queued.
pub async fn requeue_model_mismatch(db: &Database, model: &str) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE fs_node SET \
             embedded_source_version = NULL, \
             embed_error = NULL, \
             embed_attempts = 0, \
             embed_retry_at = NULL \
         WHERE embedded_source_version IS NOT NULL \
           AND id IN ( \
               SELECT fs_node_id FROM document_chunk \
               WHERE archived_at IS NULL \
                 AND fs_node_id IS NOT NULL \
                 AND embedding_model IS DISTINCT FROM $1 \
           )",
    )
    .bind(model)
    .execute(&**db)
    .await?;
    Ok(result.rows_affected())
}

/// Index state counts, for one user's documents or for every document.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, sqlx::FromRow)]
pub struct IndexStats {
    pub documents: i64,
    /// Text backlog: content changed since the live generation was cut.
    pub text_pending: i64,
    /// Embedding backlog: the live generation has no current vectors.
    pub embedding_pending: i64,
    /// Embedding backlog rows whose last attempt failed.
    pub failed: i64,
}

pub async fn stats(db: &Database, user_id: Option<Uuid>) -> Result<IndexStats, sqlx::Error> {
    sqlx::query_as(
        "SELECT \
             COUNT(*) AS documents, \
             COUNT(*) FILTER ( \
                 WHERE indexed_source_version IS DISTINCT FROM source_version \
             ) AS text_pending, \
             COUNT(*) FILTER ( \
                 WHERE embedded_source_version IS DISTINCT FROM indexed_source_version \
             ) AS embedding_pending, \
             COUNT(*) FILTER (WHERE embed_error IS NOT NULL) AS failed \
         FROM fs_node \
         WHERE type = 'document' AND archived_at IS NULL \
           AND ($1::uuid IS NULL OR user_id = $1)",
    )
    .bind(user_id)
    .fetch_one(&**db)
    .await
}

/// One document that is not fully indexed.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PendingDocument {
    pub path: String,
    pub text_pending: bool,
    pub updated_at: DateTime<Utc>,
    pub embed_error: Option<String>,
    pub embed_attempts: i32,
    pub embed_retry_at: Option<DateTime<Utc>>,
}

/// The documents behind [`stats`]' pending counts, failures first.
pub async fn pending_documents(
    db: &Database,
    user_id: Option<Uuid>,
    limit: i64,
) -> Result<Vec<PendingDocument>, sqlx::Error> {
    sqlx::query_as(
        "SELECT path, \
                indexed_source_version IS DISTINCT FROM source_version AS text_pending, \
                updated_at, embed_error, embed_attempts, \
                CASE WHEN embed_retry_at = 'infinity' THEN NULL ELSE embed_retry_at END \
                    AS embed_retry_at \
         FROM fs_node \
         WHERE type = 'document' \
           AND archived_at IS NULL \
           AND ($1::uuid IS NULL OR user_id = $1) \
           AND ( \
               indexed_source_version IS DISTINCT FROM source_version \
               OR embedded_source_version IS DISTINCT FROM indexed_source_version \
           ) \
         ORDER BY (embed_error IS NULL), updated_at DESC \
         LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(&**db)
    .await
}
