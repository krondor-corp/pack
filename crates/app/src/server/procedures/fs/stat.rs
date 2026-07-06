//! pg-fs traversal and authoring procedures.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::FsNode;
use pack_api::fs::*;

use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

use crate::server::procedures::common::{fs_failed, parse_path};

// ---------- fs_stat ----------

pub struct FsStat;

#[async_trait]
impl Procedure for FsStat {
    type Input = FsStatInput;
    type Output = FsStatOutput;

    fn name(&self) -> &'static str {
        "fs_stat"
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
        let stat = FsNode::stat(&ctx.state.database, &path, ctx.user.id())
            .await
            .map_err(fs_failed)?;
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
