//! Helpers shared by the fs/tag procedures: path parsing, error mapping,
//! and the wire summaries built from domain rows.

use pack_api::fs::NodeSummary;
use pack_api::tags::TagSummary;

use crate::fs::tags::TagDefinition;
use crate::fs::{FsError, FsNode, FsPath};

use super::ProcedureError;

pub(super) fn parse_path(raw: &str) -> Result<FsPath, ProcedureError> {
    FsPath::new(raw).map_err(|e| ProcedureError::InvalidParams(format!("invalid path: {e}")))
}

/// Map a pg-fs error to a soft (`isError`/`-32000`) procedure failure.
pub(super) fn fs_failed(e: FsError) -> ProcedureError {
    let msg = match e {
        FsError::NotFound(m) => format!("not found: {m}"),
        FsError::NotADocument(m) => format!("not a document: {m}"),
        FsError::NotAFolder(m) => format!("not a folder: {m}"),
        FsError::NotEmpty(m) => format!("not empty: {m}"),
        FsError::AlreadyExists(m) => format!("already exists: {m}"),
        FsError::InvalidPath(m) => format!("invalid path: {m}"),
        other => format!("fs error: {other}"),
    };
    ProcedureError::Failed(msg)
}

pub(super) fn node_summary(n: &FsNode) -> NodeSummary {
    NodeSummary {
        path: n.path().as_str().to_string(),
        kind: n.node_type().as_str().to_string(),
        size_bytes: n.content().map(|c| c.len() as u64),
        tags: n.tags().to_vec(),
        updated_at: n.updated_at().to_rfc3339(),
    }
}

pub(super) fn tag_summary(t: &TagDefinition) -> TagSummary {
    TagSummary {
        id: t.id().to_string(),
        name: t.name().to_string(),
        color: t.color().to_string(),
        description: t.description().map(str::to_string),
        archived_at: t.archived_at().map(|d| d.to_rfc3339()),
        created_at: t.created_at().to_rfc3339(),
        updated_at: t.updated_at().to_rfc3339(),
    }
}
