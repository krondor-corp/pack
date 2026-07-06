//! pg-fs traversal and authoring procedures.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::{FsNode, LsOptions};
use pack_api::fs::*;

use crate::server::procedures::parse_path;
use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

// ---------- fs_ls ----------

pub struct FsLs;

impl FsLs {
    /// The wire name — sourced from `pack_api::method` so the server,
    /// CLI, and browser islands share one definition.
    pub const NAME: &'static str = pack_api::method::FS_LS;
}

#[async_trait]
impl Procedure for FsLs {
    type Input = FsLsInput;
    type Output = FsLsOutput;

    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn description(&self) -> &'static str {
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

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<FsLsOutput>())
    }

    async fn run(&self, ctx: &Ctx<'_>, input: FsLsInput) -> Result<FsLsOutput, ProcedureError> {
        let path = parse_path(&input.path)?;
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
