use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::documents::GetDocumentOutput;

use super::{document_ref_schema, resolve_document};
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

/// Cap on returned content to keep responses bounded.
const MAX_CONTENT_BYTES: usize = 256 * 1024;

pub use pack_api::documents::get::GetDocument;

#[async_trait]
impl Procedure for GetDocument {
    fn description() -> &'static str {
        "Read a document by id or by path, with its content (capped at 256 KiB), tags and lock \
         state. Use `ls` to browse the tree for paths, or `search_documents` to find a document \
         by what it says."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "document": document_ref_schema("The document to read, by its id or its path.")
            },
            "required": ["document"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<GetDocumentOutput, ProcedureError> {
        let doc = resolve_document(ctx, &self.document).await?;
        let full = doc.content();
        let truncated = full.len() > MAX_CONTENT_BYTES;
        let content = if truncated {
            // Back off to a char boundary — a fixed byte slice panics when the
            // cap lands inside a multi-byte character.
            let mut cut = MAX_CONTENT_BYTES;
            while !full.is_char_boundary(cut) {
                cut -= 1;
            }
            &full[..cut]
        } else {
            full
        };
        Ok(GetDocumentOutput {
            id: doc.id().to_string(),
            path: doc.path().as_str().to_string(),
            name: doc.name().to_string(),
            content: content.to_string(),
            size_bytes: full.len() as u64,
            truncated,
            tags: doc.tags().to_vec(),
            effective_tags: doc.effective_tags().to_vec(),
            locked: doc.is_locked(),
            created_at: doc.created_at().to_rfc3339(),
            updated_at: doc.updated_at().to_rfc3339(),
        })
    }
}
