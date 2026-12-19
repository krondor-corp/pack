//! Document procedures: read, browse, create, organize and edit documents.
//!
//! Every op on an existing document or folder takes a [`DocumentRef`], its
//! id or its path. None of them creates anything: only `create_document` and
//! `mkdir` do. Content edits go through the document's live room
//! (`fs/sync`), so an open editor sees them and nothing is overwritten.

pub mod copy;
pub mod create;
pub mod get;
pub mod insert;
pub mod list;
pub mod ls;
pub mod mkdir;
pub mod mv;
pub mod patch;
pub mod replace;
pub mod rm;
pub mod section;
pub mod update;

use pack_api::documents::{ContentChange, DocumentRef, DocumentSummary, Entry};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::fs::{Document, FsError, FsNode};
use crate::server::procedures::{parse_path, Ctx, ProcedureError};

/// The JSON Schema for a [`DocumentRef`] param.
pub(in crate::server::procedures) fn document_ref_schema(description: &str) -> Value {
    json!({
        "description": description,
        "anyOf": [
            {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "The id. It survives a rename; the path doesn't." }
                },
                "required": ["id"],
                "additionalProperties": false
            },
            {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "The absolute path, e.g. `/notes/idea.md`." }
                },
                "required": ["path"],
                "additionalProperties": false
            }
        ]
    })
}

/// Find the caller's live document or folder. Nothing there, or someone
/// else's, is the same `not found`.
async fn resolve_node(ctx: &Ctx<'_>, target: &DocumentRef) -> Result<FsNode, ProcedureError> {
    let db = &ctx.state.database;
    match target {
        DocumentRef::Id { id } => {
            let uuid = Uuid::parse_str(id)
                .map_err(|_| ProcedureError::InvalidParams(format!("invalid id: {id}")))?;
            FsNode::by_id(db, uuid, ctx.user.id())
                .await?
                .ok_or_else(|| FsError::NotFound(format!("id {id}")).into())
        }
        DocumentRef::Path { path } => {
            let path = parse_path(path)?;
            FsNode::resolve(db, &path, ctx.user.id())
                .await?
                .node
                .ok_or_else(|| FsError::NotFound(path.to_string()).into())
        }
    }
}

/// As [`resolve_node`], refusing a folder.
pub(in crate::server::procedures) async fn resolve_document(
    ctx: &Ctx<'_>,
    target: &DocumentRef,
) -> Result<Document, ProcedureError> {
    Ok(Document::try_from(resolve_node(ctx, target).await?)?)
}

fn summary(node: &FsNode) -> DocumentSummary {
    DocumentSummary {
        id: node.id().to_string(),
        path: node.path().as_str().to_string(),
        name: node.name().to_string(),
        size_bytes: node.content().map(|c| c.len()).unwrap_or(0) as u64,
        tags: node.tags().to_vec(),
        locked: node.is_locked(),
        created_at: node.created_at().to_rfc3339(),
        updated_at: node.updated_at().to_rfc3339(),
    }
}

fn entry(node: &FsNode) -> Entry {
    Entry {
        id: node.id().to_string(),
        path: node.path().as_str().to_string(),
        name: node.name().to_string(),
        kind: node.node_type().as_str().to_string(),
        size_bytes: node
            .is_document()
            .then(|| node.content().map(|c| c.len()).unwrap_or(0) as u64),
        updated_at: node.updated_at().to_rfc3339(),
    }
}

/// The API-key write-stamp for a write that did not name tags: merge the
/// key's tags into the node's current ones. A no-op for session callers and
/// unscoped keys.
async fn stamp(ctx: &Ctx<'_>, node_id: Uuid) -> Result<(), ProcedureError> {
    if !ctx.has_stamp() {
        return Ok(());
    }
    let db = &ctx.state.database;
    let current = FsNode::tag_names(db, node_id).await?;
    let names = ctx.stamp_tags(current);
    FsNode::set_tags(db, node_id, &names, ctx.user.id())
        .await
        .map_err(|e| ProcedureError::Failed(format!("saved, but failed to apply tags: {e}")))?;
    Ok(())
}

/// Run a content edit through the document's live room. `change` gets the
/// current text, including anything an open editor has not saved yet, and
/// returns the new text or the reason to refuse.
pub(in crate::server::procedures) async fn change_content(
    ctx: &Ctx<'_>,
    target: &DocumentRef,
    change: impl FnOnce(&str) -> Result<String, String>,
) -> Result<ContentChange, ProcedureError> {
    let doc = resolve_document(ctx, target).await?;
    if doc.is_locked() {
        return Err(FsError::Locked(doc.path().to_string()).into());
    }

    let mut old_size = 0;
    let new_content = ctx
        .state
        .sync
        .update_text(doc.id(), ctx.user.id(), None, |current| {
            old_size = current.len();
            change(current)
        })
        .await?;

    // A content edit is a write: it carries the key's tags like any other.
    stamp(ctx, doc.id()).await?;

    Ok(ContentChange {
        id: doc.id().to_string(),
        path: doc.path().as_str().to_string(),
        old_size_bytes: old_size as u64,
        new_size_bytes: new_content.len() as u64,
        indexing: "queued".to_string(),
    })
}
