use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::documents::Entry;

use super::{document_ref_schema, entry, resolve_node};
use crate::fs::FsNode;
use crate::server::procedures::{parse_path, Ctx, Procedure, ProcedureError};

pub use pack_api::documents::mv::Mv;

#[async_trait]
impl Procedure for Mv {
    fn description() -> &'static str {
        "Move or rename a document or folder by giving it a new path. A folder moves with \
         everything in it, ids are kept, and a path that is already taken is refused rather \
         than overwritten."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "document": document_ref_schema("The document or folder to move, by its id or its path."),
                "new_path": { "type": "string", "description": "The path to move or rename it to." }
            },
            "required": ["document", "new_path"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<Entry, ProcedureError> {
        let node = resolve_node(ctx, &self.document).await?;
        let new_path = parse_path(&self.new_path)?;
        let moved = FsNode::mv(&ctx.state.database, node.path(), &new_path, ctx.user.id()).await?;
        Ok(entry(&moved))
    }
}
