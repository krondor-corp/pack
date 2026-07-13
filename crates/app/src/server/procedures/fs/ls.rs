//! pg-fs traversal and authoring procedures.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::{FsNode, LsOptions};
use pack_api::fs::*;

use crate::server::procedures::parse_path;
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

// ---------- fs_ls ----------

pub use pack_api::fs::ls::FsLs;

#[async_trait]
impl Procedure for FsLs {
    fn description() -> &'static str {
        "List the immediate children of a directory in the document filesystem. \
         Returns each entry's path, kind (document|folder), size in bytes (for documents), \
         tags, and last-updated timestamp."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path, e.g. '/' or '/notes'." }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<FsLsOutput, ProcedureError> {
        let path = parse_path(&self.path)?;
        let opts = LsOptions {
            deep: false,
            ..Default::default()
        };
        let children = FsNode::ls(&ctx.state.database, &path, &opts, ctx.user.id()).await?;
        let entries = children.iter().map(NodeSummary::from).collect();
        Ok(FsLsOutput {
            path: path.as_str().to_string(),
            entries,
        })
    }
}
