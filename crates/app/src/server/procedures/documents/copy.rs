use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::documents::DocumentSummary;

use super::{document_ref_schema, resolve_document, stamp, summary};
use crate::fs::{FsError, FsNode};
use crate::server::procedures::{parse_path, Ctx, Procedure, ProcedureError};

pub use pack_api::documents::copy::CopyDocument;

#[async_trait]
impl Procedure for CopyDocument {
    fn description() -> &'static str {
        "Copy a document's content to a new path. The copy starts with no tags and unlocked. \
         A path that is already taken is refused, and folders cannot be copied."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "document": document_ref_schema("The document to copy, by its id or its path."),
                "new_path": { "type": "string", "description": "The path of the copy." }
            },
            "required": ["document", "new_path"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<DocumentSummary, ProcedureError> {
        let db = &ctx.state.database;
        let new_path = parse_path(&self.new_path)?;
        let source = resolve_document(ctx, &self.document).await?;

        // Copy what an open editor shows, not what was last saved.
        let content = match ctx.state.sync.flush(source.id()).await {
            Ok(()) => resolve_document(ctx, &self.document)
                .await?
                .content()
                .to_string(),
            // A locked document has nothing unsaved worth waiting for.
            Err(_) => source.content().to_string(),
        };

        let body = Some(content.as_str()).filter(|c| !c.is_empty());
        let copy = FsNode::create_document(db, &new_path, body, ctx.user.id()).await?;
        stamp(ctx, copy.id()).await?;

        let copy = FsNode::by_id(db, copy.id(), ctx.user.id())
            .await?
            .ok_or_else(|| FsError::NotFound(new_path.to_string()))?;
        Ok(summary(&copy))
    }
}
