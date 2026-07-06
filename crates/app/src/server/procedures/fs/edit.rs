//! pg-fs traversal and authoring procedures.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::{DocumentVersion, FsNode};
use pack_api::fs::*;

use crate::server::procedures::parse_path;
use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

// ---------- fs_edit ----------

pub struct FsEdit;

impl FsEdit {
    /// The wire name — sourced from `pack_api::method` so the server,
    /// CLI, and browser islands share one definition.
    pub const NAME: &'static str = pack_api::method::FS_EDIT;
}

#[async_trait]
impl Procedure for FsEdit {
    type Input = FsEditInput;
    type Output = FsEditOutput;

    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn description(&self) -> &'static str {
        const_format::formatcp!(
            "Make a targeted edit to an existing document by replacing a unique substring. \
             `old_str` must appear EXACTLY ONCE in the file — include enough surrounding \
             context (whitespace, neighbouring lines) to disambiguate. \
             The edit is recorded as a new `document_version` so history is preserved, the \
             live CRDT room (if any editor session is open) is synchronised, and the document \
             is re-queued for embedding. Use this for surgical updates instead of rewriting \
             the file with `{}`.",
            super::write::FsWrite::NAME
        )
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

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<FsEditOutput>())
    }

    async fn run(&self, ctx: &Ctx<'_>, input: FsEditInput) -> Result<FsEditOutput, ProcedureError> {
        let state = ctx.state;
        let path = parse_path(&input.path)?;
        let (old_str, new_str) = (input.old_str.as_str(), input.new_str.as_str());

        if old_str.is_empty() {
            return Err(ProcedureError::InvalidParams(
                "`old_str` must be non-empty".into(),
            ));
        }
        if old_str == new_str {
            return Err(ProcedureError::InvalidParams(
                "`old_str` and `new_str` are identical — no edit to apply".into(),
            ));
        }

        let node = FsNode::cat(&state.database, &path, ctx.user.id()).await?;
        let original = node.content().unwrap_or("");

        match original.matches(old_str).count() {
            0 => {
                return Err(ProcedureError::Failed(format!(
                    "`old_str` not found in {path} — verify the exact text (whitespace, casing, line endings)"
                )));
            }
            1 => {}
            n => {
                return Err(ProcedureError::Failed(format!(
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
        FsNode::write(&state.database, &path, body, ctx.user.id()).await?;

        state.tasks.enqueue_chunk_embed(node_id);

        // An edit is a write — it carries the API-key stamp like fs_write and
        // set_tags do, so a scoped agent's edits stay labeled.
        if ctx.has_stamp() {
            let current = FsNode::tag_names(&state.database, node_id).await?;
            let names = ctx.stamp_tags(current);
            FsNode::set_tags(&state.database, node_id, &names, ctx.user.id())
                .await
                .map_err(|e| {
                    ProcedureError::Failed(format!("edited {path} but failed to apply tags: {e}"))
                })?;
        }

        Ok(FsEditOutput {
            path: path.as_str().to_string(),
            node_id: node_id.to_string(),
            old_size_bytes: original.len() as u64,
            new_size_bytes: new_content.len() as u64,
            indexing: "queued".to_string(),
        })
    }
}
