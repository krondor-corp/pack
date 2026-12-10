use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::workspace::{Backlink, ListDocumentBacklinksOutput};

use crate::fs::FsNode;
use crate::server::procedures::documents::{document_ref_schema, resolve_document};
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

pub use pack_api::workspace::backlinks::ListDocumentBacklinks;

#[async_trait]
impl Procedure for ListDocumentBacklinks {
    fn description() -> &'static str {
        "The documents whose content references this one with `ref:doc:<id>`."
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

    async fn run(self, ctx: &Ctx<'_>) -> Result<ListDocumentBacklinksOutput, ProcedureError> {
        let doc = resolve_document(ctx, &self.document).await?;
        let backlinks = FsNode::backlinks_to(&ctx.state.database, doc.id(), ctx.user.id())
            .await?
            .iter()
            .map(|node| Backlink {
                id: node.id().to_string(),
                path: node.path().as_str().to_string(),
                name: node.name().to_string(),
            })
            .collect();
        Ok(ListDocumentBacklinksOutput { backlinks })
    }
}
