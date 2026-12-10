use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::documents::DocumentSummary;

use super::summary;
use crate::fs::{FsError, FsNode};
use crate::server::procedures::{parse_path, parse_tags, Ctx, Procedure, ProcedureError};

pub use pack_api::documents::create::CreateDocument;

#[async_trait]
impl Procedure for CreateDocument {
    fn description() -> &'static str {
        "Create a document at a path, with its content and tags. Parent folders are created \
         automatically, and a path that is already taken is refused rather than overwritten. To \
         change an existing document's content use the content procedures \
         (`patch_document_content`, `replace_document_content`, …); for its tags or lock state, \
         `update_document`; to move or rename it, `mv`."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute path of the new document, e.g. `/notes/idea.md`." },
                "content": { "type": "string", "description": "The document's content (Markdown). Omit for an empty document." },
                "tags": { "type": "array", "items": { "type": "string" }, "description": "The document's tags. Each must already be registered (`list_tags`, `create_tag`)." }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<DocumentSummary, ProcedureError> {
        let db = &ctx.state.database;
        let path = parse_path(&self.path)?;
        // Validate tags before creating, so a bad name does not leave a
        // half-made document behind.
        let tags = self.tags.map(parse_tags).transpose()?;

        let content = self.content.as_deref().filter(|c| !c.is_empty());
        let node = FsNode::create_document(db, &path, content, ctx.user.id()).await?;

        if tags.is_some() || ctx.has_stamp() {
            let names = ctx.stamp_tags(tags.unwrap_or_default());
            if let Err(e) = FsNode::set_tags(db, node.id(), &names, ctx.user.id()).await {
                return Err(ProcedureError::Failed(format!(
                    "created {path} but failed to apply tags: {e}"
                )));
            }
        }

        let node = FsNode::by_id(db, node.id(), ctx.user.id())
            .await?
            .ok_or_else(|| FsError::NotFound(path.to_string()))?;
        Ok(summary(&node))
    }
}
