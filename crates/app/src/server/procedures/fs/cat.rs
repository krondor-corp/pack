//! pg-fs traversal and authoring procedures.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::FsNode;
use pack_api::fs::*;

use crate::server::procedures::parse_path;
use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

/// Cap on `fs_cat` content to keep responses bounded.
const MAX_CAT_BYTES: usize = 256 * 1024;

// ---------- fs_cat ----------

pub struct FsCat;

impl FsCat {
    /// The wire name — sourced from `pack_api::method` so the server,
    /// CLI, and browser islands share one definition.
    pub const NAME: &'static str = pack_api::method::FS_CAT;
}

#[async_trait]
impl Procedure for FsCat {
    type Input = FsCatInput;
    type Output = FsCatOutput;

    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn description(&self) -> &'static str {
        "Read a document by its pg-fs path. Returns the file's text content (capped at 256 KiB) \
         and metadata."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": { "path": { "type": "string" } },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<FsCatOutput>())
    }

    async fn run(&self, ctx: &Ctx<'_>, input: FsCatInput) -> Result<FsCatOutput, ProcedureError> {
        let path = parse_path(&input.path)?;
        let node = FsNode::cat(&ctx.state.database, &path, ctx.user.id()).await?;
        let full = node.content().unwrap_or("");
        let truncated = full.len() > MAX_CAT_BYTES;
        let content = if truncated {
            // Back off to a char boundary — a fixed byte slice panics when the
            // cap lands inside a multi-byte character.
            let mut cut = MAX_CAT_BYTES;
            while !full.is_char_boundary(cut) {
                cut -= 1;
            }
            &full[..cut]
        } else {
            full
        };
        Ok(FsCatOutput {
            path: node.path().as_str().to_string(),
            kind: node.node_type().as_str().to_string(),
            content: content.to_string(),
            size_bytes: full.len() as u64,
            truncated,
            tags: node.tags().to_vec(),
            updated_at: node.updated_at().to_rfc3339(),
        })
    }
}
