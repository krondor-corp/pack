//! MCP tools backed by `TagDefinition`. Read-only tag introspection for
//! tool-using agents that want to discover what tags exist before running
//! tag-scoped queries.
//!
//! Co-owned with chunker: this file also houses `SearchByTagsTool` (T-010).
//! Keep impls independent — no shared state beyond the `tag_summary` emitter.

use async_trait::async_trait;
use serde_json::{json, Value};

use pack_core::database::models::{FsError, FsNode, ResolveState, TagDefinition};
use pack_core::database::types::FsPath;

use crate::database::models::User;
use crate::http::mcp::tool::{Tool, ToolError};
use crate::state::AppState;

/// Shape one tag row for MCP consumers. Reuse from any sibling tool impl.
pub(super) fn tag_summary(t: &TagDefinition) -> Value {
    json!({
        "id": t.id(),
        "name": t.name(),
        "color": t.color(),
        "description": t.description(),
        "archived_at": t.archived_at().map(|d| d.to_rfc3339()),
        "created_at": t.created_at().to_rfc3339(),
        "updated_at": t.updated_at().to_rfc3339(),
    })
}

pub struct ListTagsTool;

#[async_trait]
impl Tool for ListTagsTool {
    fn name(&self) -> &str {
        "list_tags"
    }

    fn description(&self) -> &str {
        "List tag definitions with their metadata (id, name, color, description, timestamps). \
         Returns active tags by default, ordered by name. Set `include_archived=true` to also \
         return archived tags. Optional `prefix` filters results to names that start with the \
         given string (case-insensitive). Useful for discovering what tags exist before calling \
         `search_by_tags`."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "include_archived": {
                    "type": "boolean",
                    "default": false,
                    "description": "Include archived tags in the result. Defaults to false."
                },
                "prefix": {
                    "type": "string",
                    "description": "Case-insensitive name prefix filter. Empty string returns all tags."
                }
            },
            "additionalProperties": false,
        })
    }

    async fn call(&self, user: &User, args: &Value, state: &AppState) -> Result<Value, ToolError> {
        let include_archived = match args.get("include_archived") {
            Some(Value::Bool(b)) => *b,
            Some(Value::Null) | None => false,
            Some(_) => {
                return Err(ToolError::InvalidArgs(
                    "`include_archived` must be a boolean".into(),
                ));
            }
        };

        let prefix = match args.get("prefix") {
            Some(Value::String(s)) => Some(s.to_lowercase()),
            Some(Value::Null) | None => None,
            Some(_) => {
                return Err(ToolError::InvalidArgs("`prefix` must be a string".into()));
            }
        };

        let tags = if include_archived {
            TagDefinition::list_including_archived(user.id(), &state.database)
                .await
                .map_err(|e| ToolError::Internal(format!("database query failed: {e}")))?
        } else {
            TagDefinition::list(user.id(), &state.database)
                .await
                .map_err(|e| ToolError::Internal(format!("database query failed: {e}")))?
        };

        let entries: Vec<Value> = tags
            .iter()
            .filter(|t| match prefix.as_deref() {
                Some(p) if !p.is_empty() => t.name().to_lowercase().starts_with(p),
                _ => true,
            })
            .map(tag_summary)
            .collect();

        Ok(json!({
            "content": [
                { "type": "text", "text": json!({ "tags": entries }).to_string() }
            ],
            "isError": false,
        }))
    }
}

/// Replace the tag set on the document at the given path.
///
/// Replacement (not append): pass the full intended tag set every call.
/// Friendly names are accepted case-insensitively; same validation path as
/// the `/tags/for/:node_id` HTTP endpoint.
pub struct SetTagsTool;

#[async_trait]
impl Tool for SetTagsTool {
    fn name(&self) -> &str {
        "set_tags"
    }

    fn description(&self) -> &str {
        "Replace the tag set on a document by path. Pass the FULL intended tag set on every \
         call — this REPLACES existing tags rather than appending. To add a tag while keeping \
         existing ones, call `fs_stat` (or `fs_cat`) first to read the current tags, then \
         pass the merged set. Friendly names are accepted case-insensitively."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path of the document." },
                "tags": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Full replacement tag set. Empty array clears all tags."
                }
            },
            "required": ["path", "tags"],
            "additionalProperties": false,
        })
    }

    async fn call(&self, user: &User, args: &Value, state: &AppState) -> Result<Value, ToolError> {
        let raw_path = args
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::InvalidArgs("missing `path`".into()))?;
        let path = FsPath::new(raw_path)
            .map_err(|e| ToolError::InvalidArgs(format!("invalid path: {e}")))?;

        let tags: Vec<String> = match args.get("tags") {
            Some(Value::Array(items)) => items
                .iter()
                .map(|v| {
                    v.as_str()
                        .ok_or_else(|| ToolError::InvalidArgs("each tag must be a string".into()))
                        .map(str::to_owned)
                })
                .collect::<Result<_, _>>()?,
            Some(_) | None => {
                return Err(ToolError::InvalidArgs(
                    "`tags` must be an array of strings".into(),
                ));
            }
        };

        let node_id = match FsNode::resolve(&state.database, &path, user.id()).await {
            Ok(res) if matches!(res.state, ResolveState::Document) => {
                // Document branch always populates `node`.
                res.node.expect("Document state implies node present").id()
            }
            Ok(_) => {
                return Ok(json!({
                    "content": [{ "type": "text", "text": format!("not a document: {path}") }],
                    "isError": true,
                }))
            }
            Err(e) => {
                return Ok(json!({
                    "content": [{ "type": "text", "text": format!("resolve failed: {e}") }],
                    "isError": true,
                }))
            }
        };

        match FsNode::set_tags(&state.database, node_id, &tags, user.id()).await {
            Ok(node) => Ok(json!({
                "content": [{
                    "type": "text",
                    "text": json!({
                        "path": node.path().as_str(),
                        "tags": node.tags(),
                    }).to_string()
                }],
                "isError": false,
            })),
            Err(FsError::NotFound(m)) => Ok(json!({
                "content": [{ "type": "text", "text": format!("not found: {m}") }],
                "isError": true,
            })),
            Err(e) => Ok(json!({
                "content": [{ "type": "text", "text": format!("set_tags failed: {e}") }],
                "isError": true,
            })),
        }
    }
}
