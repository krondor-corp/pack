use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::documents::ContentChange;

use super::{change_content, document_ref_schema};
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

pub use pack_api::documents::replace::ReplaceDocumentContent;

#[async_trait]
impl Procedure for ReplaceDocumentContent {
    fn description() -> &'static str {
        "Replace a document's whole content, for a rewrite of most or all of it. The document \
         must exist: use `create_document` for a new one. For smaller changes prefer \
         `patch_document_content`, `replace_document_section` or `insert_document_content`, \
         which leave the rest of the document, and anyone else's edits to it, alone."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "document": document_ref_schema("The document to rewrite, by its id or its path."),
                "content": { "type": "string", "description": "The document's complete new content (Markdown)." }
            },
            "required": ["document", "content"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<ContentChange, ProcedureError> {
        let content = self.content;
        change_content(ctx, &self.document, |_| Ok(content)).await
    }
}
