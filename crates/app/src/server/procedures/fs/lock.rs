use async_trait::async_trait;
use serde_json::{json, Value};

pub use pack_api::fs::lock::FsLock;
use pack_api::fs::lock::FsLockOutput;

use crate::fs::Document;
use crate::server::procedures::parse_path;
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

#[async_trait]
impl Procedure for FsLock {
    fn description() -> &'static str {
        "Lock a document: content writes, edits, restores, and deletion are refused until it is \
         unlocked. Use this to freeze finalized documents (specs, decisions, published notes) so \
         no agent or editor session can change them. Idempotent — locking a locked document keeps \
         the original lock time. Tags and reads remain available."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path of the document to lock." }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<FsLockOutput, ProcedureError> {
        let path = parse_path(&self.path)?;
        let doc = Document::read(&ctx.state.database, &path, ctx.user.id()).await?;
        let doc = doc.lock(&ctx.state.database).await?;
        // Live editor sessions must start refusing immediately.
        ctx.state.sync.set_locked(doc.id(), true);
        Ok(FsLockOutput {
            path: doc.path().as_str().to_string(),
            locked_at: doc.locked_at().map(|t| t.to_rfc3339()).unwrap_or_default(),
        })
    }
}
