//! Semantic search over document chunks, with optional tag filtering.
//!
//! Tag-filtering note: `crates/app/src/ai/search.rs` is chunker-owned scope,
//! so we don't push the filter into its SQL. Instead we over-fetch with a
//! larger internal limit, then post-filter by tags in Rust.

use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::search::{SearchHitOut, SearchInput, SearchOutput, TagMatch};

use crate::fs::search::{search_documents, SearchError, SearchHit};

use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

/// Internal ceiling when a tag filter is applied — we fetch this many raw
/// hits from the embedder, then whittle down with the tag filter.
const TAG_FILTER_OVERFETCH: u32 = 200;

pub struct SearchDocuments;

impl SearchDocuments {
    /// The wire name — sourced from `pack_api::method` so the server,
    /// CLI, and browser islands share one definition.
    pub const NAME: &'static str = pack_api::method::SEARCH_DOCUMENTS;
}

#[async_trait]
impl Procedure for SearchDocuments {
    type Input = SearchInput;
    type Output = SearchOutput;

    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn description(&self) -> &'static str {
        "Semantic search over indexed document chunks. Returns up to `limit` hits ordered by \
         cosine similarity. Each hit carries the fs_node path, the heading-path breadcrumb, the \
         chunk content, and a score in [-1, 1]. Pass `tags` (case-insensitive, friendly names \
         accepted) to restrict to documents carrying those tags; pair with `match=\"all\"` for \
         strict all-of or `match=\"any\"` for any-of (default). Unknown tags are rejected with an \
         error. An empty query returns no hits."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Free-text query. Trimmed; empty strings short-circuit to []."
                },
                "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 20 },
                "tags": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional tag filter. Case-insensitive; friendly names accepted."
                },
                "match": {
                    "type": "string",
                    "enum": ["all", "any"],
                    "default": "any",
                    "description": "How to combine tags. `all` = document must carry every tag; `any` = at least one."
                }
            },
            "required": ["query"],
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<SearchOutput>())
    }

    async fn run(&self, ctx: &Ctx<'_>, input: SearchInput) -> Result<SearchOutput, ProcedureError> {
        let state = ctx.state;

        // Trim tag entries, rejecting blanks; an all-blank list collapses to none.
        let raw_tags: Option<Vec<String>> = match input.tags {
            None => None,
            Some(arr) => {
                let mut out = Vec::with_capacity(arr.len());
                for v in arr {
                    if v.trim().is_empty() {
                        return Err(ProcedureError::InvalidParams(
                            "tag entries cannot be empty".into(),
                        ));
                    }
                    out.push(v.trim().to_string());
                }
                if out.is_empty() {
                    None
                } else {
                    Some(out)
                }
            }
        };

        let match_mode = input.match_mode.unwrap_or(TagMatch::Any);

        // Resolve friendly / mixed-case tag names to canonical TagDefinition.name.
        let canonical_tags = if let Some(raw) = &raw_tags {
            match resolve_tag_names(raw, ctx.user.id(), state).await {
                Ok(names) => Some(names),
                Err(ResolveTagsError::Unknown(unknown)) => {
                    return Err(ProcedureError::Failed(format!(
                        "unknown tag(s): {unknown:?} — tags must be registered in tag_definition",
                    )));
                }
                Err(ResolveTagsError::Db(e)) => {
                    return Err(ProcedureError::Internal(format!("tag lookup failed: {e}")));
                }
            }
        } else {
            None
        };

        // The input schema documents 1..=50; enforce it here (schemas aren't
        // validated at the transport) so callers can't push the raw limit up.
        let user_limit = input.limit.map(|v| v.clamp(1, 50));
        let search_limit = if canonical_tags.is_some() {
            Some(TAG_FILTER_OVERFETCH)
        } else {
            user_limit
        };

        let hits = search_documents(
            &state.database,
            &state.ai,
            &input.query,
            search_limit,
            ctx.user.id(),
        )
        .await
        .map_err(sanitize)?;

        let filtered = if let Some(canonical) = canonical_tags.as_deref() {
            filter_hits_by_tags(&state.database, hits, canonical, match_mode).await?
        } else {
            hits
        };

        let final_limit = user_limit.unwrap_or(20) as usize;
        let hits: Vec<SearchHitOut> = filtered
            .iter()
            .take(final_limit)
            .map(|h| SearchHitOut {
                fs_node_id: h.fs_node_id.to_string(),
                path: h.path.clone(),
                heading_path: h.heading_path.clone(),
                content: h.content.clone(),
                score: h.score,
            })
            .collect();

        Ok(SearchOutput {
            query: input.query,
            tags: canonical_tags,
            match_mode: match_mode.as_str().to_string(),
            hits,
        })
    }
}

#[derive(Debug)]
enum ResolveTagsError {
    Unknown(Vec<String>),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for ResolveTagsError {
    fn from(e: sqlx::Error) -> Self {
        ResolveTagsError::Db(e)
    }
}

/// Map each input tag to its canonical `tag_definition.name` via a
/// case-insensitive lookup among non-archived rows. Collects every input that
/// doesn't resolve into a single `Unknown` error.
async fn resolve_tag_names(
    raw: &[String],
    user_id: uuid::Uuid,
    state: &crate::state::AppState,
) -> Result<Vec<String>, ResolveTagsError> {
    let lowered: Vec<String> = raw.iter().map(|s| s.to_lowercase()).collect();
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT name FROM tag_definition \
         WHERE LOWER(name) = ANY($1) AND archived_at IS NULL AND user_id = $2",
    )
    .bind(&lowered)
    .bind(user_id)
    .fetch_all(&*state.database)
    .await?;
    let canonical_by_lower: std::collections::HashMap<String, String> =
        rows.into_iter().map(|(n,)| (n.to_lowercase(), n)).collect();

    let mut resolved = Vec::with_capacity(raw.len());
    let mut unknown = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for input in raw {
        match canonical_by_lower.get(&input.to_lowercase()) {
            Some(name) => {
                if seen.insert(name.clone()) {
                    resolved.push(name.clone());
                }
            }
            None => unknown.push(input.clone()),
        }
    }

    if !unknown.is_empty() {
        return Err(ResolveTagsError::Unknown(unknown));
    }
    Ok(resolved)
}

/// Post-filter: batch-load the *effective* tags (own + inherited from ancestor
/// folders) for every hit, then keep only hits whose tag set satisfies
/// `match_mode` against `wanted`.
async fn filter_hits_by_tags(
    db: &crate::db::Database,
    hits: Vec<SearchHit>,
    wanted: &[String],
    match_mode: TagMatch,
) -> Result<Vec<SearchHit>, ProcedureError> {
    if hits.is_empty() {
        return Ok(hits);
    }
    let ids: Vec<uuid::Uuid> = hits.iter().map(|h| h.fs_node_id).collect();
    let rows: Vec<(uuid::Uuid, Vec<String>)> =
        sqlx::query_as("SELECT id, effective_tags FROM fs_node_with_tags WHERE id = ANY($1)")
            .bind(&ids)
            .fetch_all(&**db)
            .await
            .map_err(|e| ProcedureError::Internal(format!("fs_node tag lookup failed: {e}")))?;
    let tags_by_id: std::collections::HashMap<uuid::Uuid, Vec<String>> = rows.into_iter().collect();

    Ok(hits
        .into_iter()
        .filter(|h| match tags_by_id.get(&h.fs_node_id) {
            Some(node_tags) => match match_mode {
                TagMatch::All => wanted.iter().all(|w| node_tags.iter().any(|t| t == w)),
                TagMatch::Any => wanted.iter().any(|w| node_tags.iter().any(|t| t == w)),
            },
            None => false,
        })
        .collect())
}

/// Redact `SearchError` to a fixed shape so a future dependency upgrade can't
/// widen the surface and leak credentials.
fn sanitize(e: SearchError) -> ProcedureError {
    let msg = match e {
        SearchError::Embed(_) => "embedding service failed",
        SearchError::Db(_) => "database query failed",
    };
    ProcedureError::Internal(msg.to_string())
}
