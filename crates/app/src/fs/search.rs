//! Hybrid search over live `document_chunk` rows: a BM25 lexical arm
//! (pg_search) and a vector arm (pgvector), fused with reciprocal rank
//! fusion.
//!
//! Two entry points over the same sources: [`search_chunks`] ranks passages
//! (retrieval), [`search_documents`] ranks documents (a palette, a picker).
//!
//! Three arms: BM25 over chunk content, BM25 over fs_node.path (the
//! source_code tokenizer splits filenames — "runtime shape" finds
//! runtime-shape.md), and vectors gated by a relevance floor.
//!
//! The lexical/path CTEs are the only pg_search-specific SQL in the
//! codebase — if pg_search ever becomes untenable (it's AGPL and young),
//! swap those CTEs for `ts_rank`/`ILIKE` and drop the bm25 index
//! migrations; nothing outside this file changes.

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
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
}

/// One passage, from [`search_chunks`].
#[derive(Debug, Clone, Serialize)]
pub struct ChunkHit {
    pub fs_node_id: Uuid,
    pub path: String,
    pub heading_path: Vec<String>,
    pub content: String,
    /// Normalized RRF score in `(0, 1]`; 1.0 = ranked first by BOTH the
    /// lexical and the vector arm.
    pub score: f32,
}

/// Run a hybrid (BM25 + vector, RRF-fused) search against live chunks in the
/// user's pack. If the query cannot be embedded, the search is lexical only.
///
/// Returns up to `limit` hits (capped at `MAX_LIMIT`) ordered by fused score.
/// An empty query string returns `Ok(vec![])` without touching the DB or the
/// embedder. Results are scoped by `fs_node.user_id`.
///
/// The `|||` operator is pg_search's match-disjunction: the bound string is
/// tokenized, never parsed as query syntax, so raw user input is safe.
pub async fn search_chunks(
    db: &Database,
    ai: &Ai,
    query: &str,
    limit: Option<u32>,
    user_id: Uuid,
) -> Result<Vec<ChunkHit>, SearchError> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let limit = limit
        .map(|v| (v as i64).clamp(1, MAX_LIMIT))
        .unwrap_or(DEFAULT_LIMIT);

    // A query embedding is optional: when the provider is down the vector
    // arm contributes nothing and the lexical arms still answer.
    let embedding: Option<Vector> = match embed_query_cached(ai, trimmed).await {
        Ok(vector) => Some(Vector::from(vector)),
        Err(e) => {
            tracing::warn!(error = %e, "query embedding failed; searching lexically only");
            None
        }
    };

    let rows: Vec<SearchRow> = sqlx::query_as(
        "WITH lexical AS ( \
             SELECT dc.id, ROW_NUMBER() OVER (ORDER BY pdb.score(dc.id) DESC) AS r \
             FROM document_chunk dc \
             JOIN fs_node fs ON fs.id = dc.fs_node_id \
             WHERE dc.archived_at IS NULL \
               AND fs.archived_at IS NULL \
               AND fs.user_id = $3 \
               AND dc.content ||| $4 \
             LIMIT $2 \
         ), \
         semantic AS ( \
             SELECT dc.id, ROW_NUMBER() OVER (ORDER BY dc.embedding <=> $1) AS r \
             FROM document_chunk dc \
             JOIN fs_node fs ON fs.id = dc.fs_node_id \
             WHERE $1::vector IS NOT NULL \
               AND dc.archived_at IS NULL \
               AND dc.embedding IS NOT NULL \
               AND fs.archived_at IS NULL \
               AND fs.user_id = $3 \
               AND 1 - (dc.embedding <=> $1) >= $6 \
             LIMIT $2 \
         ), \
         path_arm AS ( \
             SELECT dc.id, ROW_NUMBER() OVER (ORDER BY pdb.score(fs.id) DESC) AS r \
             FROM fs_node fs \
             JOIN document_chunk dc \
                 ON dc.fs_node_id = fs.id \
                AND dc.position = 0 \
                AND dc.archived_at IS NULL \
             WHERE fs.user_id = $3 \
               AND fs.archived_at IS NULL \
               AND fs.path ||| $4 \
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
    .bind(MIN_SIMILARITY)
    .fetch_all(&**db)
    .await?;

    let mut hits: Vec<ChunkHit> = rows.into_iter().map(ChunkHit::from).collect();

    // Chunkless fallback: every arm above reads through document_chunk, so a
    // document with no live chunks (not yet through the index drain's text
    // step, or empty) would otherwise be invisible even to
    // a search for its own NAME. Match such docs by path and synthesize hits
    // from the node itself.
    let orphans: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT fn.id, fn.path, LEFT(fn.content, 300) \
         FROM fs_node fn \
         WHERE fn.user_id = $1 \
           AND fn.archived_at IS NULL \
           AND fn.type = 'document' \
           AND fn.path ||| $2 \
           AND NOT EXISTS ( \
               SELECT 1 FROM document_chunk dc \
               WHERE dc.fs_node_id = fn.id AND dc.archived_at IS NULL \
           ) \
         ORDER BY pdb.score(fn.id) DESC \
         LIMIT $3",
    )
    .bind(user_id)
    .bind(trimmed)
    .bind(limit)
    .fetch_all(&**db)
    .await?;

    for (rank, (id, path, content)) in orphans.into_iter().enumerate() {
        // Score as a lone path-arm hit at this rank — same normalization as
        // the fused query, capped well below dual-arm matches.
        let score = ((RRF_K + 1.0) / 2.0 / (RRF_K + rank as f64 + 1.0)) as f32;
        hits.push(ChunkHit {
            fs_node_id: id,
            path,
            heading_path: Vec::new(),
            content: content.unwrap_or_default(),
            score,
        });
    }
    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits.truncate(limit as usize);

    Ok(hits)
}

#[derive(sqlx::FromRow)]
struct SearchRow {
    fs_node_id: Uuid,
    path: String,
    heading_path: Vec<String>,
    content: String,
    score: f64,
}

impl From<SearchRow> for ChunkHit {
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

/// One document, from [`search_documents`].
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct DocumentHit {
    pub id: Uuid,
    pub path: String,
    /// Normalized RRF score in `(0, 1]`, as for chunks.
    pub score: f64,
    /// Where the snippet sits in the document; empty when the document
    /// matched on its path alone.
    pub heading_path: Vec<String>,
    /// The best-matching passage, or the start of the document when it
    /// matched on its path alone.
    pub snippet: String,
}

// Many chunks collapse into one document, so the chunk sources are read
// deeper than the number of documents asked for.
const CHUNKS_PER_DOCUMENT: i64 = 5;

/// Rank the user's documents against a query. The same sources as
/// [`search_chunks`], fused per document instead of per passage:
///
/// - a document scores on content by its best chunk, in each of the lexical
///   and the vector source;
/// - a match on the path ranks the document itself, so one with no chunks
///   yet (not through the index drain, or empty) is still found.
///
/// If the query cannot be embedded, the search is lexical only.
pub async fn search_documents(
    db: &Database,
    ai: &Ai,
    query: &str,
    limit: Option<u32>,
    user_id: Uuid,
) -> Result<Vec<DocumentHit>, SearchError> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let limit = limit
        .map(|v| (v as i64).clamp(1, MAX_LIMIT))
        .unwrap_or(DEFAULT_LIMIT);
    let chunk_depth = limit * CHUNKS_PER_DOCUMENT;

    let embedding: Option<Vector> = match embed_query_cached(ai, trimmed).await {
        Ok(vector) => Some(Vector::from(vector)),
        Err(e) => {
            tracing::warn!(error = %e, "query embedding failed; searching lexically only");
            None
        }
    };

    let hits = sqlx::query_as::<_, DocumentHit>(
        "WITH lexical_chunks AS ( \
             SELECT dc.id, dc.fs_node_id, pdb.score(dc.id)::float8 AS relevance \
             FROM document_chunk dc \
             JOIN fs_node fs ON fs.id = dc.fs_node_id \
             WHERE dc.archived_at IS NULL \
               AND fs.archived_at IS NULL \
               AND fs.user_id = $3 \
               AND dc.content ||| $4 \
             ORDER BY pdb.score(dc.id) DESC \
             LIMIT $7 \
         ), \
         semantic_chunks AS ( \
             SELECT dc.id, dc.fs_node_id, (dc.embedding <=> $1)::float8 AS distance \
             FROM document_chunk dc \
             JOIN fs_node fs ON fs.id = dc.fs_node_id \
             WHERE $1::vector IS NOT NULL \
               AND dc.archived_at IS NULL \
               AND dc.embedding IS NOT NULL \
               AND fs.archived_at IS NULL \
               AND fs.user_id = $3 \
               AND 1 - (dc.embedding <=> $1) >= $6 \
             ORDER BY dc.embedding <=> $1 \
             LIMIT $7 \
         ), \
         lexical AS ( \
             SELECT fs_node_id AS id, \
                    ROW_NUMBER() OVER (ORDER BY MAX(relevance) DESC) AS r \
             FROM lexical_chunks GROUP BY fs_node_id \
         ), \
         semantic AS ( \
             SELECT fs_node_id AS id, \
                    ROW_NUMBER() OVER (ORDER BY MIN(distance)) AS r \
             FROM semantic_chunks GROUP BY fs_node_id \
         ), \
         by_path AS ( \
             SELECT fs.id, ROW_NUMBER() OVER (ORDER BY pdb.score(fs.id) DESC) AS r \
             FROM fs_node fs \
             WHERE fs.user_id = $3 \
               AND fs.archived_at IS NULL \
               AND fs.type = 'document' \
               AND fs.path ||| $4 \
             ORDER BY pdb.score(fs.id) DESC \
             LIMIT $2 \
         ), \
         rrf AS ( \
             SELECT id, 1.0 / ($5 + r) AS s FROM lexical \
             UNION ALL \
             SELECT id, 1.0 / ($5 + r) AS s FROM semantic \
             UNION ALL \
             SELECT id, 1.0 / ($5 + r) AS s FROM by_path \
         ), \
         ranked AS ( \
             SELECT id, LEAST(1.0, SUM(s) * ($5 + 1.0) / 2.0)::float8 AS score \
             FROM rrf GROUP BY id \
             ORDER BY score DESC \
             LIMIT $2 \
         ) \
         SELECT fs.id AS id, \
                fs.path AS path, \
                ranked.score AS score, \
                COALESCE(best.heading_path, ARRAY[]::text[]) AS heading_path, \
                COALESCE(best.content, LEFT(fs.content, 300), '') AS snippet \
         FROM ranked \
         JOIN fs_node fs ON fs.id = ranked.id \
         LEFT JOIN LATERAL ( \
             SELECT dc.heading_path, dc.content \
             FROM ( \
                 SELECT id, 0 AS source, -relevance AS rank_key \
                 FROM lexical_chunks WHERE fs_node_id = fs.id \
                 UNION ALL \
                 SELECT id, 1 AS source, distance AS rank_key \
                 FROM semantic_chunks WHERE fs_node_id = fs.id \
             ) matched \
             JOIN document_chunk dc ON dc.id = matched.id \
             ORDER BY matched.source, matched.rank_key \
             LIMIT 1 \
         ) best ON TRUE \
         ORDER BY ranked.score DESC, fs.path",
    )
    .bind(embedding)
    .bind(limit)
    .bind(user_id)
    .bind(trimmed)
    .bind(RRF_K)
    .bind(MIN_SIMILARITY)
    .bind(chunk_depth)
    .fetch_all(&**db)
    .await?;

    Ok(hits)
}
