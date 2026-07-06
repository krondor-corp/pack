//! Pure-vector search over live `document_chunk` rows.
//!
//! Hybrid retrieval (BM25 + RRF fusion, tag filters, per-user ACLs) is
//! deliberately out of scope here — this is the first pass.

use pgvector::Vector;
use serde::Serialize;
use uuid::Uuid;

use crate::db::Database;
use crate::fs::search::{Ai, EmbedError};

const DEFAULT_LIMIT: i64 = 20;
// Generous safety cap only — callers enforce their own user-facing limits
// (the search procedure caps user input at 50 but over-fetches 200 when
// post-filtering by tags; a cap of 50 here silently neutered that).
const MAX_LIMIT: i64 = 500;

#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error("embed query failed: {0}")]
    Embed(#[from] EmbedError),
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub fs_node_id: Uuid,
    pub path: String,
    pub heading_path: Vec<String>,
    pub content: String,
    /// Cosine similarity in `[-1, 1]`; 1.0 = identical direction.
    pub score: f32,
}

/// Run a vector-similarity search against live chunks in the user's pack.
///
/// Returns up to `limit` hits (capped at `MAX_LIMIT`) ordered by cosine
/// similarity. An empty query string returns `Ok(vec![])` without touching
/// the DB or the embedder. Results are scoped by `fs_node.user_id`.
pub async fn search_documents(
    db: &Database,
    ai: &Ai,
    query: &str,
    limit: Option<u32>,
    user_id: Uuid,
) -> Result<Vec<SearchHit>, SearchError> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let limit = limit
        .map(|v| (v as i64).clamp(1, MAX_LIMIT))
        .unwrap_or(DEFAULT_LIMIT);

    let embedding = Vector::from(ai.embedder.embed_query(trimmed).await?);

    let rows: Vec<SearchRow> = sqlx::query_as(
        "SELECT \
             dc.fs_node_id AS fs_node_id, \
             fs.path AS path, \
             dc.heading_path AS heading_path, \
             dc.content AS content, \
             1 - (dc.embedding <=> $1) AS score \
         FROM document_chunk dc \
         JOIN fs_node fs ON fs.id = dc.fs_node_id \
         WHERE dc.archived_at IS NULL \
           AND fs.user_id = $3 \
         ORDER BY dc.embedding <=> $1 \
         LIMIT $2",
    )
    .bind(embedding)
    .bind(limit)
    .bind(user_id)
    .fetch_all(&**db)
    .await?;

    Ok(rows.into_iter().map(SearchHit::from).collect())
}

#[derive(sqlx::FromRow)]
struct SearchRow {
    fs_node_id: Uuid,
    path: String,
    heading_path: Vec<String>,
    content: String,
    score: f64,
}

impl From<SearchRow> for SearchHit {
    fn from(row: SearchRow) -> Self {
        Self {
            fs_node_id: row.fs_node_id,
            path: row.path,
            heading_path: row.heading_path,
            content: row.content,
            score: row.score as f32,
        }
    }
}
