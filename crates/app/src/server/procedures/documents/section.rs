use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::documents::ContentChange;

use super::{change_content, document_ref_schema};
use crate::fs::document::sections;
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

pub use pack_api::documents::section::ReplaceDocumentSection;

#[async_trait]
impl Procedure for ReplaceDocumentSection {
    fn description() -> &'static str {
        "Rewrite or delete one section of a document: a heading and everything under it, up to \
         the next heading of the same or a higher level (so its subsections are included). With \
         `content`, the heading is kept and its body replaced. Without it, the heading and its \
         body are removed. The rest of the document is untouched."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "document": document_ref_schema("The document to edit, by its id or its path."),
                "heading": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "The section's heading, outermost first, as search hits report it in `heading_path`. A shorter path works when it names one section only." },
                "content": { "type": "string", "description": "The new body under the heading (Markdown, without the heading line). Omit to delete the section." }
            },
            "required": ["document", "heading"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<ContentChange, ProcedureError> {
        let (heading, content) = (self.heading, self.content);
        change_content(ctx, &self.document, |text| {
            sections::replace_section(text, &heading, content.as_deref()).map_err(|e| e.to_string())
        })
        .await
    }
}
