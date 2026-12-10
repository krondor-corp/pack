use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::documents::Entry;

use super::entry;
use crate::fs::FsNode;
use crate::server::procedures::{parse_path, Ctx, Procedure, ProcedureError};

pub use pack_api::documents::mkdir::Mkdir;

#[async_trait]
impl Procedure for Mkdir {
    fn description() -> &'static str {
        "Create a folder at a path, along with any parent folders it needs. A folder that \
         already exists is returned as it is. Creating a document makes its parent folders, so \
         use this for a folder that starts empty."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute path of the folder, e.g. `/research`." }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<Entry, ProcedureError> {
        let path = parse_path(&self.path)?;
        let node = FsNode::mkdir(&ctx.state.database, &path, ctx.user.id()).await?;
        Ok(entry(&node))
    }
}
