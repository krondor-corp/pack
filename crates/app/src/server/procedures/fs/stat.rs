//! pg-fs traversal and authoring procedures.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::FsNode;
use pack_api::fs::*;

use crate::server::procedures::parse_path;
use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

// ---------- fs_stat ----------

pub struct FsStat;

impl FsStat {
    /// The wire name — referenced by the MCP catalogue and by other
    /// procedures' descriptions, so it lives in one place.
    pub const NAME: &'static str = "fs_stat";
}

#[async_trait]
impl Procedure for FsStat {
    type Input = FsStatInput;
    type Output = FsStatOutput;

    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn description(&self) -> &'static str {
        "Return metadata for a path without reading content: kind, size, tags, and timestamps."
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
        Some(schema_of::<FsStatOutput>())
    }

    async fn run(&self, ctx: &Ctx<'_>, input: FsStatInput) -> Result<FsStatOutput, ProcedureError> {
        let path = parse_path(&input.path)?;
        let stat = FsNode::stat(&ctx.state.database, &path, ctx.user.id()).await?;
        Ok(FsStatOutput {
            path: stat.path.as_str().to_string(),
            kind: stat.node_type.as_str().to_string(),
            size_bytes: stat.size.map(|s| s as u64),
            tags: stat.tags,
            effective_tags: stat.effective_tags,
            created_at: stat.created_at.to_rfc3339(),
            updated_at: stat.updated_at.to_rfc3339(),
        })
    }
}
