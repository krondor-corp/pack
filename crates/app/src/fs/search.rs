//! Hybrid search over live `document_chunk` rows: a BM25 lexical arm
//! (pg_search) and a vector arm (pgvector), fused with reciprocal rank
//! fusion.
//!
//! The lexical CTE is the only pg_search-specific SQL in the codebase — if
//! pg_search ever becomes untenable (it's AGPL and young), swap that one CTE
//! for `ts_rank`/`websearch_to_tsquery` and drop the bm25 index migration;
//! nothing outside this file changes.

use std::collections::HashMap;
use std::sync::Mutex;

use pgvector::Vector;
use serde::Serialize;
use uuid::Uuid;

use crate::ai_ml::{Ai, EmbedError};
use crate::db::Database;

const DEFAULT_LIMIT: i64 = 20;
// Generous safety cap only — callers enforce their own user-facing limits
// (the search procedure caps user input at 50 but over-fetches 200 when
// post-filtering by tags; a cap of 50 here silently neutered that).
const MAX_LIMIT: i64 = 500;

// Reciprocal rank fusion: each arm contributes 1/(K + rank). K=60 is the
// canonical constant — small enough that rank 1 clearly beats rank 10, large
// enough that a single arm can't drown out the other.
const RRF_K: f64 = 60.0;

// The semantic arm's relevance floor: nearest-neighbor ALWAYS has neighbors,
// so without a floor a nonsense query surfaces the whole corpus ranked by
// noise. Cosine similarity below this is "not actually about the query".
// (voyage-context-3: related content sits ≳0.45; unrelated ≲0.3.)
const MIN_SIMILARITY: f64 = 0.35;

// Query-embedding cache: a persistent view filter re-runs the same query on
// every tree navigation; don't pay an embeddings-API round trip per click.
// Tiny and crude on purpose — cleared wholesale when full.
const EMBED_CACHE_CAP: usize = 64;
static EMBED_CACHE: Mutex<Option<HashMap<String, Vec<f32>>>> = Mutex::new(None);

async fn embed_query_cached(ai: &Ai, query: &str) -> Result<Vec<f32>, EmbedError> {
    if let Ok(guard) = EMBED_CACHE.lock() {
        if let Some(hit) = guard.as_ref().and_then(|m| m.get(query)) {
            return Ok(hit.clone());
        }
    }
    let fresh = ai.embedder.embed_query(query).await?;
    if let Ok(mut guard) = EMBED_CACHE.lock() {
        let map = guard.get_or_insert_with(HashMap::new);
        if map.len() >= EMBED_CACHE_CAP {
            map.clear();
        }
        map.insert(query.to_string(), fresh.clone());
    }
    Ok(fresh)
}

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
    /// Normalized RRF score in `(0, 1]`; 1.0 = ranked first by BOTH the
    /// lexical and the vector arm.
    pub score: f32,
}

/// Run a hybrid (BM25 + vector, RRF-fused) search against live chunks in the
/// user's pack.
///
/// Returns up to `limit` hits (capped at `MAX_LIMIT`) ordered by fused score.
/// An empty query string returns `Ok(vec![])` without touching the DB or the
/// embedder. Results are scoped by `fs_node.user_id`.
///
/// The `|||` operator is pg_search's match-disjunction: the bound string is
/// tokenized, never parsed as query syntax, so raw user input is safe.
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

    let embedding = Vector::from(embed_query_cached(ai, trimmed).await?);

    // Escape ILIKE metacharacters for the path arm — the query is matched as
    // a literal substring of the path, not a pattern.
    let path_needle = trimmed
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");

    let rows: Vec<SearchRow> = sqlx::query_as(
        "WITH lexical AS ( \
             SELECT dc.id, ROW_NUMBER() OVER (ORDER BY pdb.score(dc.id) DESC) AS r \
             FROM document_chunk dc \
             JOIN fs_node fs ON fs.id = dc.fs_node_id \
             WHERE dc.archived_at IS NULL \
               AND fs.user_id = $3 \
               AND dc.content ||| $4 \
             LIMIT $2 \
         ), \
         semantic AS ( \
             SELECT dc.id, ROW_NUMBER() OVER (ORDER BY dc.embedding <=> $1) AS r \
             FROM document_chunk dc \
             JOIN fs_node fs ON fs.id = dc.fs_node_id \
             WHERE dc.archived_at IS NULL \
               AND fs.user_id = $3 \
               AND 1 - (dc.embedding <=> $1) >= $7 \
             LIMIT $2 \
         ), \
         path_arm AS ( \
             SELECT dc.id, ROW_NUMBER() OVER (ORDER BY length(fs.path)) AS r \
             FROM document_chunk dc \
             JOIN fs_node fs ON fs.id = dc.fs_node_id \
             WHERE dc.archived_at IS NULL \
               AND fs.user_id = $3 \
               AND dc.position = 0 \
               AND fs.path ILIKE '%' || $6 || '%' ESCAPE '\\' \
             LIMIT $2 \
         ), \
         rrf AS ( \
             SELECT id, 1.0 / ($5 + r) AS s FROM lexical \
             UNION ALL \
             SELECT id, 1.0 / ($5 + r) AS s FROM semantic \
             UNION ALL \
             SELECT id, 1.0 / ($5 + r) AS s FROM path_arm \
         ) \
         SELECT \
             dc.fs_node_id AS fs_node_id, \
             fs.path AS path, \
             dc.heading_path AS heading_path, \
             dc.content AS content, \
             LEAST(1.0, SUM(rrf.s) * ($5 + 1.0) / 2.0)::float8 AS score \
         FROM rrf \
         JOIN document_chunk dc ON dc.id = rrf.id \
         JOIN fs_node fs ON fs.id = dc.fs_node_id \
         GROUP BY dc.id, dc.fs_node_id, fs.path, dc.heading_path, dc.content \
         ORDER BY score DESC \
         LIMIT $2",
    )
    .bind(embedding)
    .bind(limit)
    .bind(user_id)
    .bind(trimmed)
    .bind(RRF_K)
    .bind(&path_needle)
    .bind(MIN_SIMILARITY)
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
