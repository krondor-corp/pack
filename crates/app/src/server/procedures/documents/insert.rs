use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::documents::{ContentChange, InsertPosition};

use super::{change_content, document_ref_schema};
use crate::fs::document::sections;
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

pub use pack_api::documents::insert::InsertDocumentContent;

#[async_trait]
impl Procedure for InsertDocumentContent {
    fn description() -> &'static str {
        "Insert text into a document at its start, its end, or directly below one of its \
         headings, without touching the rest. The text is added as its own block, separated by \
         a blank line."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "document": document_ref_schema("The document to edit, by its id or its path."),
                "content": { "type": "string", "minLength": 1, "description": "The Markdown to insert." },
                "position": { "type": "string", "enum": ["start", "end", "after_heading"], "description": "Where to insert. `after_heading` needs `heading`." },
                "heading": { "type": "array", "items": { "type": "string" }, "description": "The heading to insert below, outermost first, e.g. [\"Architecture\", \"Runtime\"]. A shorter path works when it names one heading only." }
            },
            "required": ["document", "content", "position"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<ContentChange, ProcedureError> {
        if self.content.trim().is_empty() {
            return Err(ProcedureError::InvalidParams(
                "`content` must be non-empty".into(),
            ));
        }
        let heading = self.heading.unwrap_or_default();
        if self.position == InsertPosition::AfterHeading && heading.is_empty() {
            return Err(ProcedureError::InvalidParams(
                "`heading` is required when `position` is `after_heading`".into(),
            ));
        }
        let (content, position) = (self.content, self.position);

        change_content(ctx, &self.document, |text| match position {
            InsertPosition::Start => Ok(sections::insert_block(text, 0, &content)),
            InsertPosition::End => Ok(sections::insert_block(text, text.len(), &content)),
            InsertPosition::AfterHeading => {
                sections::insert_after_heading(text, &heading, &content).map_err(|e| e.to_string())
            }
        })
        .await
    }
}
