//! Search procedures. Two entry points over the same index:
//! `search_chunks` returns passages (retrieval), `search_documents` returns
//! documents (a palette, a picker). They share the query shape and the tag
//! filter and differ in what is ranked.
//!
//! The tag filter is applied after ranking: the search over-fetches, then
//! keeps the hits whose document carries the tags (own or inherited).

pub mod chunks;
pub mod documents;

use std::collections::HashSet;

use pack_api::search::TagMatch;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::fs::search::SearchError;
use crate::server::procedures::{Ctx, ProcedureError};

/// How many ranked hits to read when a tag filter will thin them out.
const TAG_FILTER_OVERFETCH: u32 = 200;
const DEFAULT_LIMIT: u32 = 20;
const MAX_LIMIT: u32 = 50;

/// The input schema both search procedures share.
fn input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "Words or a natural-language description to search for. An empty query returns no hits."
            },
            "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 20 },
            "tags": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Only documents carrying these tags, own or inherited from a folder. Case-insensitive."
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

/// A search request with its tags resolved and its limits settled.
struct Prepared {
    /// Canonical tag names to filter by, if any.
    tags: Option<Vec<String>>,
    match_mode: TagMatch,
    /// How many ranked hits to read from the index.
    fetch: u32,
    /// How many hits to return.
    limit: usize,
}

async fn prepare(
    ctx: &Ctx<'_>,
    tags: Option<Vec<String>>,
    match_mode: Option<TagMatch>,
    limit: Option<u32>,
) -> Result<Prepared, ProcedureError> {
    // Trim tag entries, rejecting blanks; an empty list is no filter.
    let raw_tags: Option<Vec<String>> = match tags {
        None => None,
        Some(given) => {
            let mut out = Vec::with_capacity(given.len());
            for tag in given {
                if tag.trim().is_empty() {
                    return Err(ProcedureError::InvalidParams(
                        "tag entries cannot be empty".into(),
                    ));
                }
                out.push(tag.trim().to_string());
            }
            (!out.is_empty()).then_some(out)
        }
    };

    // Resolve friendly / mixed-case tag names to canonical TagDefinition.name.
    let tags = match &raw_tags {
        None => None,
        Some(raw) => match resolve_tag_names(raw, ctx.user.id(), ctx.state).await {
            Ok(names) => Some(names),
            Err(ResolveTagsError::Unknown(unknown)) => {
                return Err(ProcedureError::Failed(format!(
                    "unknown tag(s): {unknown:?} — tags must be registered in tag_definition",
                )));
            }
            Err(ResolveTagsError::Db(e)) => {
                return Err(ProcedureError::Internal(format!("tag lookup failed: {e}")));
            }
        },
    };

    // The schema documents 1..=50; enforce it here (schemas aren't validated
    // at the transport) so callers can't push the raw limit up.
    let limit = limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    Ok(Prepared {
        fetch: if tags.is_some() {
            TAG_FILTER_OVERFETCH
        } else {
            limit
        },
        tags,
        match_mode: match_mode.unwrap_or(TagMatch::Any),
        limit: limit as usize,
    })
}

/// Of `ids`, the documents whose *effective* tags (own + inherited from
/// ancestor folders) satisfy `match_mode` against `wanted`.
async fn documents_with_tags(
    db: &crate::db::Database,
    ids: &[Uuid],
    wanted: &[String],
    match_mode: TagMatch,
) -> Result<HashSet<Uuid>, ProcedureError> {
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let rows: Vec<(Uuid, Vec<String>)> =
        sqlx::query_as("SELECT id, effective_tags FROM fs_node_with_tags WHERE id = ANY($1)")
            .bind(ids)
            .fetch_all(&**db)
            .await
            .map_err(|e| ProcedureError::Internal(format!("fs_node tag lookup failed: {e}")))?;

    Ok(rows
        .into_iter()
        .filter(|(_, node_tags)| match match_mode {
            TagMatch::All => wanted.iter().all(|w| node_tags.contains(w)),
            TagMatch::Any => wanted.iter().any(|w| node_tags.contains(w)),
        })
        .map(|(id, _)| id)
        .collect())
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
    for raw_name in raw {
        match canonical_by_lower.get(&raw_name.to_lowercase()) {
            Some(name) => {
                if seen.insert(name.clone()) {
                    resolved.push(name.clone());
                }
            }
            None => unknown.push(raw_name.clone()),
        }
    }

    if !unknown.is_empty() {
        return Err(ResolveTagsError::Unknown(unknown));
    }
    Ok(resolved)
}

/// Redact `SearchError` to a fixed shape so a future dependency upgrade can't
/// widen the surface and leak credentials.
fn sanitize(e: SearchError) -> ProcedureError {
    let msg = match e {
        SearchError::Db(_) => "database query failed",
    };
    ProcedureError::Internal(msg.to_string())
}
