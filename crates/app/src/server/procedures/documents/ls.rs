use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::documents::LsOutput;

use super::entry;
use crate::fs::{FsNode, FsPath, LsOptions};
use crate::server::procedures::{parse_path, Ctx, Procedure, ProcedureError};

pub use pack_api::documents::ls::Ls;

#[async_trait]
impl Procedure for Ls {
    fn description() -> &'static str {
        "Look around the document tree: the documents and folders inside a folder (the root `/` \
         by default), folders first, then by name. Pass `deep` for the whole subtree. Entries \
         carry a path and name, no content or tags: get a document for those."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "The folder to look in. Omit for the root (`/`)." },
                "deep": { "type": "boolean", "default": false, "description": "List everything under the folder, nested folders included." }
            },
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<LsOutput, ProcedureError> {
        let path = match self.path.as_deref() {
            Some(raw) => parse_path(raw)?,
            None => FsPath::root(),
        };
        let nodes = FsNode::ls(
            &ctx.state.database,
            &path,
            &LsOptions {
                deep: self.deep,
                ..Default::default()
            },
            ctx.user.id(),
        )
        .await?;
        Ok(LsOutput {
            path: path.as_str().to_string(),
            entries: nodes.iter().map(entry).collect(),
        })
    }
}
