//! pg-fs traversal and authoring procedures.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::{FsNode, ResolveState};
use pack_api::fs::*;

use crate::server::procedures::parse_path;
use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

// ---------- fs_write ----------

pub struct FsWrite;

impl FsWrite {
    /// The wire name — sourced from `pack_api::method` so the server,
    /// CLI, and browser islands share one definition.
    pub const NAME: &'static str = pack_api::method::FS_WRITE;
}

#[async_trait]
impl Procedure for FsWrite {
    type Input = FsWriteInput;
    type Output = FsWriteOutput;

    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn description(&self) -> &'static str {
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

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<FsWriteOutput>())
    }

    async fn run(
        &self,
        ctx: &Ctx<'_>,
        input: FsWriteInput,
    ) -> Result<FsWriteOutput, ProcedureError> {
        let state = ctx.state;
        let path = parse_path(&input.path)?;

        if !input.overwrite {
            // Resolve to detect an existing document. Folders / virtual paths
            // can't be overwritten by `write` anyway — let `FsNode::write`
            // surface those errors so we don't duplicate its logic.
            match FsNode::resolve(&state.database, &path, ctx.user.id()).await {
                Ok(res) if matches!(res.state, ResolveState::Document) => {
                    return Err(ProcedureError::Failed(format!(
                        "refusing to overwrite existing document at {path} — pass `overwrite: true` to replace"
                    )));
                }
                Ok(_) => {}
                Err(e) => return Err(e.into()),
            }
        }

        let body = if input.content.is_empty() {
            None
        } else {
            Some(input.content.as_str())
        };
        let node = FsNode::write(&state.database, &path, body, ctx.user.id()).await?;

        // Queue indexing before touching tags — a tag failure must not strand
        // the file without chunks/embeddings.
        state.tasks.enqueue_chunk_embed(node.id());

        // API-key write-stamp (Ctx::stamp_tags): explicit `tags` replace the
        // set; with none given, the document's current tags are preserved and
        // the key's tags merged in. `tag_names` is a junction-only read — the
        // write's RETURNING row is base-table and carries no tags, and there's
        // no reason to re-read content we just wrote.
        let tags = if input.tags.is_none() && !ctx.has_stamp() {
            // No tag changes — report the document's real (surviving) tags.
            FsNode::tag_names(&state.database, node.id()).await?
        } else {
            let base = match input.tags {
                Some(v) => v,
                None => FsNode::tag_names(&state.database, node.id()).await?,
            };
            let names = ctx.stamp_tags(base);
            FsNode::set_tags(&state.database, node.id(), &names, ctx.user.id())
                .await
                .map_err(|e| {
                    // Write + indexing already succeeded; surface the tag failure
                    // but don't lose the path.
                    ProcedureError::Failed(format!("wrote {path} but failed to apply tags: {e}"))
                })?
                .tags()
                .to_vec()
        };

        Ok(FsWriteOutput {
            path: node.path().as_str().to_string(),
            node_id: node.id().to_string(),
            size_bytes: node.content().map(|c| c.len()).unwrap_or(0) as u64,
            tags,
            indexing: "queued".to_string(),
        })
    }
}
