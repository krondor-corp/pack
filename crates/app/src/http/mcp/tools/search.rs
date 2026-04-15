//! MCP tool for semantic search over document chunks, with optional tag
//! filtering.
//!
//! Tag-filtering note: `crates/app/src/ai/search.rs` is chunker-owned scope,
//! so we don't push the filter into its SQL. Instead we over-fetch with a
//! larger internal limit, then post-filter by tags in Rust. Tag filters are
//! typically selective (a user filters to a handful of tags at most), so this
//! is fine for the MVP. A future chunker-side rewrite can move the filter
//! into the SQL for efficiency.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::ai::{search_documents, SearchError, SearchHit};
use crate::database::models::User;
use crate::http::mcp::tool::{Tool, ToolError};
use crate::state::AppState;

/// Internal ceiling when a tag filter is applied — we fetch this many raw
/// hits from the embedder, then whittle down with the tag filter. Chosen to
/// fit comfortably in the vector-search path without hammering pg-fs.
const TAG_FILTER_OVERFETCH: u32 = 200;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum TagMatch {
    All,
    Any,
}

pub struct SearchDocumentsTool;

#[async_trait]
impl Tool for SearchDocumentsTool {
    fn name(&self) -> &str {
        "search_documents"
    }

    fn description(&self) -> &str {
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
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 50,
                    "default": 20
                },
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

    async fn call(&self, user: &User, args: &Value, state: &AppState) -> Result<Value, ToolError> {
        let query = args
            .get("query")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::InvalidArgs("missing `query`".into()))?;

        let requested_limit: Option<u32> = match args.get("limit") {
            Some(v) => Some(v.as_u64().ok_or_else(|| {
                ToolError::InvalidArgs("`limit` must be a positive integer".into())
            })? as u32),
            None => None,
        };

        let raw_tags: Option<Vec<String>> = match args.get("tags") {
            Some(Value::Null) | None => None,
            Some(Value::Array(arr)) => {
                let mut out = Vec::with_capacity(arr.len());
                for v in arr {
                    match v.as_str() {
                        Some(s) if !s.trim().is_empty() => out.push(s.trim().to_string()),
                        Some(_) => {
                            return Err(ToolError::InvalidArgs(
                                "tag entries cannot be empty".into(),
                            ));
                        }
                        None => {
                            return Err(ToolError::InvalidArgs("each tag must be a string".into()));
                        }
                    }
                }
                if out.is_empty() {
                    None
                } else {
                    Some(out)
                }
            }
            Some(_) => {
                return Err(ToolError::InvalidArgs(
                    "`tags` must be an array of strings".into(),
                ));
            }
        };

        let match_mode = match args.get("match") {
            Some(Value::String(s)) => match s.as_str() {
                "all" => TagMatch::All,
                "any" => TagMatch::Any,
                other => {
                    return Err(ToolError::InvalidArgs(format!(
                        "`match` must be \"all\" or \"any\", got {other:?}"
                    )));
                }
            },
            Some(Value::Null) | None => TagMatch::Any,
            Some(_) => {
                return Err(ToolError::InvalidArgs("`match` must be a string".into()));
            }
        };

        // Resolve friendly / mixed-case tag names to canonical TagDefinition.name.
        let canonical_tags = if let Some(raw) = &raw_tags {
            match resolve_tag_names(raw, user.id(), state).await {
                Ok(names) => Some(names),
                Err(ResolveTagsError::Unknown(unknown)) => {
                    return Ok(json!({
                        "content": [
                            { "type": "text", "text": format!(
                                "unknown tag(s): {unknown:?} — tags must be registered in tag_definition",
                            ) }
                        ],
                        "isError": true,
                    }));
                }
                Err(ResolveTagsError::Db(e)) => {
                    return Err(ToolError::Internal(format!("tag lookup failed: {e}")));
                }
            }
        } else {
            None
        };

        let search_limit = if canonical_tags.is_some() {
            Some(TAG_FILTER_OVERFETCH)
        } else {
            requested_limit
        };

        let hits = match search_documents(
            &state.database,
            &state.ai,
            query,
            search_limit,
            user.id(),
        )
        .await
        {
            Ok(hits) => hits,
            Err(e) => return Err(sanitize(e)),
        };

        let filtered = if let Some(canonical) = canonical_tags.as_deref() {
            filter_hits_by_tags(&state.database, hits, canonical, match_mode).await?
        } else {
            hits
        };

        let final_limit = requested_limit.unwrap_or(20) as usize;
        let truncated: Vec<&SearchHit> = filtered.iter().take(final_limit).collect();

        let entries: Vec<Value> = truncated
            .iter()
            .map(|h| {
                json!({
                    "fs_node_id": h.fs_node_id,
                    "path": h.path,
                    "heading_path": h.heading_path,
                    "content": h.content,
                    "score": h.score,
                })
            })
            .collect();
        let payload = json!({
            "query": query,
            "tags": canonical_tags,
            "match": match_mode.as_str(),
            "hits": entries,
        });
        Ok(json!({
            "content": [
                { "type": "text", "text": payload.to_string() }
            ],
            "isError": false,
        }))
    }
}

impl TagMatch {
    fn as_str(self) -> &'static str {
        match self {
            TagMatch::All => "all",
            TagMatch::Any => "any",
        }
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
/// case-insensitive lookup among non-archived rows. Collects every input
/// that doesn't resolve into a single `Unknown` error so the agent sees the
/// whole list at once rather than fixing them one-by-one.
async fn resolve_tag_names(
    raw: &[String],
    user_id: uuid::Uuid,
    state: &AppState,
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
        let key = input.to_lowercase();
        match canonical_by_lower.get(&key) {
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

/// Post-filter: batch-load `fs_node.tags` for every hit's `fs_node_id`, then
/// keep only hits whose tag set satisfies `match_mode` against `wanted`.
/// Hit order is preserved (score descending).
async fn filter_hits_by_tags(
    db: &crate::database::Database,
    hits: Vec<SearchHit>,
    wanted: &[String],
    match_mode: TagMatch,
) -> Result<Vec<SearchHit>, ToolError> {
    if hits.is_empty() {
        return Ok(hits);
    }
    let ids: Vec<uuid::Uuid> = hits.iter().map(|h| h.fs_node_id).collect();
    let rows: Vec<(uuid::Uuid, Vec<String>)> =
        sqlx::query_as("SELECT id, tags FROM fs_node WHERE id = ANY($1)")
            .bind(&ids)
            .fetch_all(&**db)
            .await
            .map_err(|e| ToolError::Internal(format!("fs_node tag lookup failed: {e}")))?;
    let tags_by_id: std::collections::HashMap<uuid::Uuid, Vec<String>> = rows.into_iter().collect();

    let out = hits
        .into_iter()
        .filter(|h| match tags_by_id.get(&h.fs_node_id) {
            Some(node_tags) => match match_mode {
                TagMatch::All => wanted.iter().all(|w| node_tags.iter().any(|t| t == w)),
                TagMatch::Any => wanted.iter().any(|w| node_tags.iter().any(|t| t == w)),
            },
            None => false,
        })
        .collect();
    Ok(out)
}

/// Map `SearchError` into a `ToolError::Internal` with a message that doesn't
/// leak API keys, connection strings, or other credentials. The upstream
/// `Display` impls already avoid that, but we redact to a fixed shape here so
/// a future dependency upgrade can't silently widen the surface.
fn sanitize(e: SearchError) -> ToolError {
    let msg = match e {
        SearchError::Embed(_) => "embedding service failed".to_string(),
        SearchError::Db(_) => "database query failed".to_string(),
    };
    ToolError::Internal(msg)
}
