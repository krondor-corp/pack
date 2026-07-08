use async_trait::async_trait;
use serde_json::{json, Value};

pub use pack_api::fs::unlock::FsUnlock;
use pack_api::fs::unlock::FsUnlockOutput;

use crate::fs::Document;
use crate::server::procedures::parse_path;
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

#[async_trait]
impl Procedure for FsUnlock {
    fn description() -> &'static str {
        "Unlock a previously locked document, re-enabling writes, edits, and deletion. \
         Idempotent."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path of the document to unlock." }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<FsUnlockOutput, ProcedureError> {
        let path = parse_path(&self.path)?;
        let doc = Document::read(&ctx.state.database, &path, ctx.user.id()).await?;
        let doc = doc.unlock(&ctx.state.database).await?;
        ctx.state.sync.set_locked(doc.id(), false);
        Ok(FsUnlockOutput {
            path: doc.path().as_str().to_string(),
        })
    }
}
