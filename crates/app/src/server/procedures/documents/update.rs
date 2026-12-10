use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::documents::UpdateDocumentOutput;

use super::{document_ref_schema, resolve_node};
use crate::fs::{Document, FsError, FsNode};
use crate::server::procedures::{parse_tags, Ctx, Procedure, ProcedureError};

pub use pack_api::documents::update::UpdateDocument;

#[async_trait]
impl Procedure for UpdateDocument {
    fn description() -> &'static str {
        const_format::formatcp!(
            "Change a document's tags or lock state, or a folder's tags. An omitted field is left \
             as it is. `tags` REPLACES the current set: to add one, read the current tags first \
             (`{}`) and pass the merged set. A folder's tags are inherited by every document \
             inside it. A locked document refuses content edits and removal until unlocked. This \
             never changes content or path: use the content procedures and `mv` for those.",
            pack_api::tags::get::NAME
        )
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "document": document_ref_schema("The document or folder to update, by its id or its path."),
                "tags": { "type": "array", "items": { "type": "string" }, "description": "Full replacement tag set. An empty array clears all tags." },
                "locked": { "type": "boolean", "description": "true locks the document against edits and removal; false unlocks it. Documents only." }
            },
            "required": ["document"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<UpdateDocumentOutput, ProcedureError> {
        let db = &ctx.state.database;
        let node = resolve_node(ctx, &self.document).await?;
        let tags = self.tags.map(parse_tags).transpose()?;

        if let Some(locked) = self.locked {
            let doc = Document::try_from(node.clone())?;
            if locked {
                // Save what an open editor has typed so far: once the lock
                // lands, the room can no longer be saved.
                if let Err(e) = ctx.state.sync.flush(doc.id()).await {
                    return Err(ProcedureError::Failed(format!(
                        "could not save pending edits before locking {}: {e}",
                        node.path()
                    )));
                }
                doc.lock(db).await?;
            } else {
                doc.unlock(db).await?;
            }
            // Live editor sessions must follow immediately.
            ctx.state.sync.set_locked(node.id(), locked);
        }

        if let Some(tags) = tags {
            // The key's own tags always stay on, so a scoped key cannot
            // drop its scope on a replace.
            let names = ctx.stamp_tags(tags);
            FsNode::set_tags(db, node.id(), &names, ctx.user.id()).await?;
        }

        let node = FsNode::by_id(db, node.id(), ctx.user.id())
            .await?
            .ok_or_else(|| FsError::NotFound(node.path().to_string()))?;
        Ok(UpdateDocumentOutput {
            id: node.id().to_string(),
            path: node.path().as_str().to_string(),
            kind: node.node_type().as_str().to_string(),
            tags: node.tags().to_vec(),
            effective_tags: node.effective_tags().to_vec(),
            locked: node.is_locked(),
        })
    }
}
