//! pg-fs traversal and authoring procedures.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::{FsNode, RmOptions};
use pack_api::fs::*;

use crate::server::procedures::parse_path;
use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

// ---------- fs_rm ----------

pub struct FsRm;

impl FsRm {
    /// The wire name — sourced from `pack_api::method` so the server,
    /// CLI, and browser islands share one definition.
    pub const NAME: &'static str = pack_api::method::FS_RM;
}

#[async_trait]
impl Procedure for FsRm {
    type Input = FsRmInput;
    type Output = FsRmOutput;

    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn description(&self) -> &'static str {
        "Delete a document at the given pg-fs path. The fs_node row is removed, but its \
         chunks are soft-archived so the search trail remains recoverable. \
         Refuses to remove non-empty folders unless `recursive: true`."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path to remove." },
                "recursive": {
                    "type": "boolean",
                    "default": false,
                    "description": "Required to remove a folder that has children."
                }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<FsRmOutput>())
    }

    async fn run(&self, ctx: &Ctx<'_>, input: FsRmInput) -> Result<FsRmOutput, ProcedureError> {
        let path = parse_path(&input.path)?;
        FsNode::rm(
            &ctx.state.database,
            &path,
            &RmOptions {
                recursive: input.recursive,
            },
            ctx.user.id(),
        )
        .await?;
        Ok(FsRmOutput {
            path: path.as_str().to_string(),
            removed: true,
            chunks: "archived".to_string(),
        })
    }
}
