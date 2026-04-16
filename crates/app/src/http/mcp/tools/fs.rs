//! MCP tools for pg-fs traversal and authoring.

use async_trait::async_trait;
use serde_json::{json, Value};

use pack_core::database::models::{
    DocumentVersion, FsError, FsNode, LsOptions, ResolveState, RmOptions,
};
use pack_core::database::types::FsPath;

use crate::database::models::User;
use crate::http::mcp::tool::{Tool, ToolError};
use crate::state::AppState;

/// Cap on `fs_cat` content to keep MCP responses bounded.
const MAX_CAT_BYTES: usize = 256 * 1024;

fn parse_path(args: &Value) -> Result<FsPath, ToolError> {
    let raw = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::InvalidArgs("missing `path`".into()))?;
    FsPath::new(raw).map_err(|e| ToolError::InvalidArgs(format!("invalid path: {e}")))
}

fn text_content(payload: Value) -> Value {
    json!({
        "content": [
            { "type": "text", "text": payload.to_string() }
        ],
        "isError": false,
    })
}

fn error_content(message: impl Into<String>) -> Value {
    json!({
        "content": [
            { "type": "text", "text": message.into() }
        ],
        "isError": true,
    })
}

fn map_fs_error(e: FsError) -> Value {
    match e {
        FsError::NotFound(m) => error_content(format!("not found: {m}")),
        FsError::NotADocument(m) => error_content(format!("not a document: {m}")),
        FsError::NotAFolder(m) => error_content(format!("not a folder: {m}")),
        FsError::NotEmpty(m) => error_content(format!("not empty: {m}")),
        FsError::AlreadyExists(m) => error_content(format!("already exists: {m}")),
        FsError::InvalidPath(m) => error_content(format!("invalid path: {m}")),
        other => error_content(format!("fs error: {other}")),
    }
}

fn node_summary(n: &FsNode) -> Value {
    json!({
        "path": n.path().as_str(),
        "kind": n.node_type().as_str(),
        "size_bytes": n.content().map(|c| c.len()),
        "tags": n.tags(),
        "updated_at": n.updated_at().to_rfc3339(),
    })
}

// ---------- fs_ls ----------

pub struct FsLsTool;

#[async_trait]
impl Tool for FsLsTool {
    fn name(&self) -> &str {
        "fs_ls"
    }

    fn description(&self) -> &str {
        "List the immediate children of a directory in the document filesystem. \
         Returns each entry's path, kind (document|folder), size in bytes (for documents), \
         tags, and last-updated timestamp."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path, e.g. '/' or '/notes'." }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    async fn call(&self, user: &User, args: &Value, state: &AppState) -> Result<Value, ToolError> {
        let path = parse_path(args)?;
        let opts = LsOptions { deep: false };
        match FsNode::ls(&state.database, &path, &opts, user.id()).await {
            Ok(children) => {
                let entries: Vec<Value> = children.iter().map(node_summary).collect();
                Ok(text_content(json!({
                    "path": path.as_str(),
                    "entries": entries,
                })))
            }
            Err(e) => Ok(map_fs_error(e)),
        }
    }
}

// ---------- fs_cat ----------

pub struct FsCatTool;

#[async_trait]
impl Tool for FsCatTool {
    fn name(&self) -> &str {
        "fs_cat"
    }

    fn description(&self) -> &str {
        "Read a document by its pg-fs path. Returns the file's text content (capped at 256 KiB) \
         and metadata."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    async fn call(&self, user: &User, args: &Value, state: &AppState) -> Result<Value, ToolError> {
        let path = parse_path(args)?;
        match FsNode::cat(&state.database, &path, user.id()).await {
            Ok(node) => {
                let full = node.content().unwrap_or("");
                let truncated = full.len() > MAX_CAT_BYTES;
                let content = if truncated {
                    &full[..MAX_CAT_BYTES]
                } else {
                    full
                };
                Ok(text_content(json!({
                    "path": node.path().as_str(),
                    "kind": node.node_type().as_str(),
                    "content": content,
                    "size_bytes": full.len(),
                    "truncated": truncated,
                    "tags": node.tags(),
                    "updated_at": node.updated_at().to_rfc3339(),
                })))
            }
            Err(e) => Ok(map_fs_error(e)),
        }
    }
}

// ---------- fs_stat ----------

pub struct FsStatTool;

#[async_trait]
impl Tool for FsStatTool {
    fn name(&self) -> &str {
        "fs_stat"
    }

    fn description(&self) -> &str {
        "Return metadata for a path without reading content: kind, size, tags, and timestamps."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    async fn call(&self, user: &User, args: &Value, state: &AppState) -> Result<Value, ToolError> {
        let path = parse_path(args)?;
        match FsNode::stat(&state.database, &path, user.id()).await {
            Ok(stat) => Ok(text_content(json!({
                "path": stat.path.as_str(),
                "kind": stat.node_type.as_str(),
                "size_bytes": stat.size,
                "created_at": stat.created_at.to_rfc3339(),
                "updated_at": stat.updated_at.to_rfc3339(),
            }))),
            Err(e) => Ok(map_fs_error(e)),
        }
    }
}

// ---------- fs_find_by_tags ----------

pub struct FsFindByTagsTool;

#[async_trait]
impl Tool for FsFindByTagsTool {
    fn name(&self) -> &str {
        "fs_find_by_tags"
    }

    fn description(&self) -> &str {
        "List documents whose tag set overlaps ANY of the given tags. Tags must be canonical \
         (e.g. 'email', 'user:<uuid>'). Returns matching paths with their full tag sets."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "tags": {
                    "type": "array",
                    "items": { "type": "string" },
                    "minItems": 1
                }
            },
            "required": ["tags"],
            "additionalProperties": false,
        })
    }

    async fn call(&self, user: &User, args: &Value, state: &AppState) -> Result<Value, ToolError> {
        let tags: Vec<String> = args
            .get("tags")
            .and_then(Value::as_array)
            .ok_or_else(|| ToolError::InvalidArgs("missing or non-array `tags`".into()))?
            .iter()
            .map(|v| {
                v.as_str()
                    .ok_or_else(|| ToolError::InvalidArgs("each tag must be a string".into()))
                    .map(str::to_owned)
            })
            .collect::<Result<_, _>>()?;

        if tags.is_empty() {
            return Err(ToolError::InvalidArgs("tags must be non-empty".into()));
        }

        let borrowed: Vec<&str> = tags.iter().map(String::as_str).collect();
        match FsNode::find_by_tags(&state.database, &borrowed, user.id()).await {
            Ok(nodes) => {
                let entries: Vec<Value> = nodes.iter().map(node_summary).collect();
                Ok(text_content(json!({
                    "tags": tags,
                    "entries": entries,
                })))
            }
            Err(e) => Ok(map_fs_error(e)),
        }
    }
}

// ---------- fs_write ----------

fn parse_tags_array(args: &Value) -> Result<Option<Vec<String>>, ToolError> {
    match args.get("tags") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let s = item
                    .as_str()
                    .ok_or_else(|| ToolError::InvalidArgs("each tag must be a string".into()))?;
                out.push(s.to_string());
            }
            Ok(Some(out))
        }
        Some(_) => Err(ToolError::InvalidArgs(
            "`tags` must be an array of strings".into(),
        )),
    }
}

pub struct FsWriteTool;

#[async_trait]
impl Tool for FsWriteTool {
    fn name(&self) -> &str {
        "fs_write"
    }

    fn description(&self) -> &str {
        "Create or overwrite a document at the given pg-fs path. The file is queued for \
         re-chunking + embedding, so it becomes searchable shortly after the call returns. \
         Optional `tags` replaces the document's tag set in the same call. \
         Refuses to clobber an existing file unless `overwrite: true` — set this explicitly \
         when revising or replacing prior content."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path, e.g. '/notes/idea.md'." },
                "content": { "type": "string", "description": "Full file contents. Markdown is the convention." },
                "tags": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional tag set to apply after write. Replaces (does not append to) any existing tags. Friendly names are accepted case-insensitively."
                },
                "overwrite": {
                    "type": "boolean",
                    "default": false,
                    "description": "Permit overwriting an existing file. Defaults to false to guard against accidental clobbers."
                }
            },
            "required": ["path", "content"],
            "additionalProperties": false,
        })
    }

    async fn call(&self, user: &User, args: &Value, state: &AppState) -> Result<Value, ToolError> {
        let path = parse_path(args)?;
        let content = args
            .get("content")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::InvalidArgs("missing `content`".into()))?;
        let overwrite = match args.get("overwrite") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                return Err(ToolError::InvalidArgs(
                    "`overwrite` must be a boolean".into(),
                ))
            }
        };
        let tags = parse_tags_array(args)?;

        if !overwrite {
            // Resolve to detect an existing document. Folders / virtual paths
            // can't be overwritten by `write` anyway — let `FsNode::write`
            // surface those errors so we don't duplicate its logic.
            match FsNode::resolve(&state.database, &path, user.id()).await {
                Ok(res) if matches!(res.state, ResolveState::Document) => {
                    return Ok(error_content(format!(
                        "refusing to overwrite existing document at {path} — pass `overwrite: true` to replace"
                    )));
                }
                Ok(_) => {}
                Err(e) => return Ok(map_fs_error(e)),
            }
        }

        let body = if content.is_empty() {
            None
        } else {
            Some(content)
        };
        let node = match FsNode::write(&state.database, &path, body, user.id()).await {
            Ok(n) => n,
            Err(e) => return Ok(map_fs_error(e)),
        };

        // Queue indexing before touching tags — a tag failure must not strand
        // the file without chunks/embeddings.
        state.tasks.enqueue_chunk_embed(node.id());

        let final_node = if let Some(names) = tags {
            match FsNode::set_tags(&state.database, node.id(), &names, user.id()).await {
                Ok(n) => n,
                Err(e) => {
                    // Write + indexing already succeeded; surface the tag failure
                    // but don't lose the path.
                    return Ok(error_content(format!(
                        "wrote {path} but failed to apply tags: {e}"
                    )));
                }
            }
        } else {
            node
        };

        Ok(text_content(json!({
            "path": final_node.path().as_str(),
            "node_id": final_node.id(),
            "size_bytes": final_node.content().map(|c| c.len()).unwrap_or(0),
            "tags": final_node.tags(),
            "indexing": "queued",
        })))
    }
}

// ---------- fs_edit ----------

pub struct FsEditTool;

#[async_trait]
impl Tool for FsEditTool {
    fn name(&self) -> &str {
        "fs_edit"
    }

    fn description(&self) -> &str {
        "Make a targeted edit to an existing document by replacing a unique substring. \
         `old_str` must appear EXACTLY ONCE in the file — include enough surrounding context \
         (whitespace, neighbouring lines) to disambiguate. \
         The edit is recorded as a new `document_version` so history is preserved, the live \
         CRDT room (if any editor session is open) is synchronised, and the document is \
         re-queued for embedding. Use this for surgical updates instead of rewriting the file \
         with `fs_write`."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path of the document to edit." },
                "old_str": { "type": "string", "description": "Substring to find. Must be unique in the file." },
                "new_str": { "type": "string", "description": "Replacement. Empty string deletes `old_str`." }
            },
            "required": ["path", "old_str", "new_str"],
            "additionalProperties": false,
        })
    }

    async fn call(&self, user: &User, args: &Value, state: &AppState) -> Result<Value, ToolError> {
        let path = parse_path(args)?;
        let old_str = args
            .get("old_str")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::InvalidArgs("missing `old_str`".into()))?;
        let new_str = args
            .get("new_str")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::InvalidArgs("missing `new_str`".into()))?;

        if old_str.is_empty() {
            return Err(ToolError::InvalidArgs("`old_str` must be non-empty".into()));
        }
        if old_str == new_str {
            return Err(ToolError::InvalidArgs(
                "`old_str` and `new_str` are identical — no edit to apply".into(),
            ));
        }

        let node = match FsNode::cat(&state.database, &path, user.id()).await {
            Ok(n) => n,
            Err(e) => return Ok(map_fs_error(e)),
        };
        let original = node.content().unwrap_or("");

        let occurrences = original.matches(old_str).count();
        match occurrences {
            0 => {
                return Ok(error_content(format!(
                    "`old_str` not found in {path} — verify the exact text (whitespace, casing, line endings)"
                )));
            }
            1 => {}
            n => {
                return Ok(error_content(format!(
                    "`old_str` matches {n} places in {path} — add surrounding context to make it unique"
                )));
            }
        }

        let new_content = original.replacen(old_str, new_str, 1);
        let node_id = node.id();

        // Sync the CRDT room (if anyone has the doc open) and grab the update
        // bytes for the version row. Mirrors the restore.rs pattern.
        let update_bytes = state.sync.swap_text(node_id, &new_content);

        if let Err(e) = DocumentVersion::create(
            &state.database,
            node_id,
            update_bytes,
            new_content.clone(),
            None,
        )
        .await
        {
            // Don't abort the write — the version log is best-effort, same as
            // the sync-loop's behaviour when DocumentVersion::create fails.
            tracing::error!(node_id = %node_id, error = %e, "fs_edit: document_version write failed");
        }

        let body = if new_content.is_empty() {
            None
        } else {
            Some(new_content.as_str())
        };
        if let Err(e) = FsNode::write(&state.database, &path, body, user.id()).await {
            return Ok(map_fs_error(e));
        }

        state.tasks.enqueue_chunk_embed(node_id);

        Ok(text_content(json!({
            "path": path.as_str(),
            "node_id": node_id,
            "old_size_bytes": original.len(),
            "new_size_bytes": new_content.len(),
            "indexing": "queued",
        })))
    }
}

// ---------- fs_rm ----------

pub struct FsRmTool;

#[async_trait]
impl Tool for FsRmTool {
    fn name(&self) -> &str {
        "fs_rm"
    }

    fn description(&self) -> &str {
        "Delete a document at the given pg-fs path. The fs_node row is removed, but its \
         chunks are soft-archived so the search trail remains recoverable. \
         Refuses to remove non-empty folders unless `recursive: true`."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path to remove." },
                "recursive": {
                    "type": "boolean",
                    "default": false,
                    "description": "Required to remove a folder that has children."
                }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    async fn call(&self, user: &User, args: &Value, state: &AppState) -> Result<Value, ToolError> {
        let path = parse_path(args)?;
        let recursive = match args.get("recursive") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                return Err(ToolError::InvalidArgs(
                    "`recursive` must be a boolean".into(),
                ))
            }
        };

        match FsNode::rm(&state.database, &path, &RmOptions { recursive }, user.id()).await {
            Ok(()) => Ok(text_content(json!({
                "path": path.as_str(),
                "removed": true,
                "chunks": "archived",
            }))),
            Err(e) => Ok(map_fs_error(e)),
        }
    }
}
