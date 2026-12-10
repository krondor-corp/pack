use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::documents::RmOutput;

use super::{document_ref_schema, resolve_node};
use crate::fs::{FsNode, RmOptions};
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

pub use pack_api::documents::rm::Rm;

#[async_trait]
impl Procedure for Rm {
    fn description() -> &'static str {
        "Remove a document so it no longer appears anywhere. A folder is removed with \
         everything in it, and only with `recursive: true`. A locked document, or a folder \
         holding one, is refused. Removed documents are archived, not erased."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "document": document_ref_schema("The document or folder to remove, by its id or its path."),
                "recursive": { "type": "boolean", "default": false, "description": "Required to remove a folder that is not empty, with everything in it." }
            },
            "required": ["document"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<RmOutput, ProcedureError> {
        let node = resolve_node(ctx, &self.document).await?;
        FsNode::rm(
            &ctx.state.database,
            node.path(),
            &RmOptions {
                recursive: self.recursive,
            },
            ctx.user.id(),
        )
        .await?;
        Ok(RmOutput {
            path: node.path().as_str().to_string(),
            removed: true,
        })
    }
}
