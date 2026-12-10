use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::workspace::{ChunkRow, ListDocumentChunksOutput};

use crate::fs::document::chunking::estimate_tokens;
use crate::fs::document::DocumentChunk;
use crate::server::procedures::documents::{document_ref_schema, resolve_document};
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

pub use pack_api::workspace::chunks::ListDocumentChunks;

#[async_trait]
impl Procedure for ListDocumentChunks {
    fn description() -> &'static str {
        "A document's indexed chunks, in order: what search sees for it. Includes chunks a \
         later edit replaced, marked with `archived_at`, until they are cleaned up."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "document": document_ref_schema("The document, by its id or its path.")
            },
            "required": ["document"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<ListDocumentChunksOutput, ProcedureError> {
        let doc = resolve_document(ctx, &self.document).await?;
        let chunks = DocumentChunk::list_for_node(&ctx.state.database, doc.id())
            .await
            .map_err(|e| ProcedureError::Internal(e.to_string()))?
            .iter()
            .map(|chunk| ChunkRow {
                position: chunk.position(),
                heading_path: chunk.heading_path().to_vec(),
                content: chunk.content().to_string(),
                token_estimate: estimate_tokens(chunk.content()) as u32,
                embedded: chunk.is_embedded(),
                archived_at: chunk.archived_at().map(|t| t.to_rfc3339()),
            })
            .collect();
        Ok(ListDocumentChunksOutput { chunks })
    }
}
