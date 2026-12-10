use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::documents::ContentChange;

use super::{change_content, document_ref_schema};
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

pub use pack_api::documents::patch::PatchDocumentContent;

#[async_trait]
impl Procedure for PatchDocumentContent {
    fn description() -> &'static str {
        "Find a snippet of a document and replace it, for small changes such as rewording a \
         sentence. `find` must match exactly (whitespace, casing, line endings) and exactly \
         once; when it appears more than once, pass `jump`, text that comes before the match \
         you mean, and the first match after it is replaced. Other edits to the document, \
         including ones an open editor has not saved yet, are kept. For a whole section use \
         `replace_document_section`."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "document": document_ref_schema("The document to edit, by its id or its path."),
                "find": { "type": "string", "minLength": 1, "description": "The text to find, exactly as it appears in the document." },
                "replace": { "type": "string", "description": "The text to put in its place. Empty deletes the match." },
                "jump": { "type": "string", "minLength": 1, "description": "Text to skip past before looking for `find`, when it appears more than once." }
            },
            "required": ["document", "find", "replace"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<ContentChange, ProcedureError> {
        if self.find.is_empty() {
            return Err(ProcedureError::InvalidParams(
                "`find` must be non-empty".into(),
            ));
        }
        if self.find == self.replace {
            return Err(ProcedureError::InvalidParams(
                "`find` and `replace` are identical — no edit to apply".into(),
            ));
        }
        let (find, replace, jump) = (self.find, self.replace, self.jump);

        change_content(ctx, &self.document, |text| {
            let from = match jump.as_deref().filter(|j| !j.is_empty()) {
                None => 0,
                Some(jump) => match text.find(jump) {
                    Some(at) => at + jump.len(),
                    None => return Err("`jump` not found in the document".to_string()),
                },
            };
            let region = &text[from..];
            match (region.matches(find.as_str()).count(), jump.is_some()) {
                (0, _) => Err(
                    "`find` not found — verify the exact text (whitespace, casing, line endings)"
                        .to_string(),
                ),
                (n, false) if n > 1 => Err(format!(
                    "`find` matches {n} places — add surrounding context to make it unique, or pass `jump`"
                )),
                _ => Ok(format!(
                    "{}{}",
                    &text[..from],
                    region.replacen(find.as_str(), &replace, 1)
                )),
            }
        })
        .await
    }
}
