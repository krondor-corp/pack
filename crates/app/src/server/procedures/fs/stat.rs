//! pg-fs traversal and authoring procedures.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::FsNode;
use pack_api::fs::*;

use crate::server::procedures::parse_path;
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

// ---------- fs_stat ----------

pub use pack_api::fs::stat::FsStat;

#[async_trait]
impl Procedure for FsStat {
    fn description() -> &'static str {
        "Return metadata for a path without reading content: kind, size, tags, and timestamps."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": { "path": { "type": "string" } },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<FsStatOutput, ProcedureError> {
        let path = parse_path(&self.path)?;
        let stat = FsNode::stat(&ctx.state.database, &path, ctx.user.id()).await?;
        Ok(FsStatOutput {
            path: stat.path.as_str().to_string(),
            kind: stat.node_type.as_str().to_string(),
            size_bytes: stat.size.map(|s| s as u64),
            tags: stat.tags,
            effective_tags: stat.effective_tags,
            locked: stat.locked,
            created_at: stat.created_at.to_rfc3339(),
            updated_at: stat.updated_at.to_rfc3339(),
        })
    }
}
