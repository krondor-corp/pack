//! pg-fs traversal and authoring procedures.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::{FsNode, RmOptions};
use pack_api::fs::*;

use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

use crate::server::procedures::common::{fs_failed, parse_path};

// ---------- fs_rm ----------

pub struct FsRm;

#[async_trait]
impl Procedure for FsRm {
    type Input = FsRmInput;
    type Output = FsRmOutput;

    fn name(&self) -> &'static str {
        "fs_rm"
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
        .await
        .map_err(fs_failed)?;
        Ok(FsRmOutput {
            path: path.as_str().to_string(),
            removed: true,
            chunks: "archived".to_string(),
        })
    }
}
