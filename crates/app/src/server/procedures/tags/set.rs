//! Tag introspection + mutation procedures, backed by `TagDefinition`.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::FsPath;
use crate::fs::{FsError, FsNode, ResolveState};
use pack_api::tags::{SetTagsInput, SetTagsOutput};

use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

// ---------- set_tags ----------

pub struct SetTags;

impl SetTags {
    /// The wire name — sourced from `pack_api::method` so the server,
    /// CLI, and browser islands share one definition.
    pub const NAME: &'static str = pack_api::method::SET_TAGS;
}

#[async_trait]
impl Procedure for SetTags {
    type Input = SetTagsInput;
    type Output = SetTagsOutput;

    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn description(&self) -> &'static str {
        const_format::formatcp!(
            "Replace the tag set on a document OR folder by path. Tagging a folder is inherited \
             by every document inside it (recursively) — searches and tag lookups match \
             descendants automatically, and they can still carry their own tags too. Pass the \
             FULL intended tag set on every call — this REPLACES the target's own tags rather \
             than appending. To add a tag while keeping existing ones, call `{}` first and pass \
             the merged set.",
            super::get::GetTags::NAME
        )
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path of the document or folder." },
                "tags": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Full replacement tag set. Empty array clears all tags."
                }
            },
            "required": ["path", "tags"],
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<SetTagsOutput>())
    }

    async fn run(
        &self,
        ctx: &Ctx<'_>,
        input: SetTagsInput,
    ) -> Result<SetTagsOutput, ProcedureError> {
        let db = &ctx.state.database;
        let path = FsPath::new(&input.path)
            .map_err(|e| ProcedureError::InvalidParams(format!("invalid path: {e}")))?;

        let node_id = match FsNode::resolve(db, &path, ctx.user.id()).await {
            Ok(res) => match res.state {
                ResolveState::Document | ResolveState::Folder => {
                    res.node.expect("resolved node present").id()
                }
                // A virtual folder (implied by descendants, no row of its own)
                // is materialized so it has something to hang tags on.
                ResolveState::Virtual => FsNode::mkdir(db, &path, ctx.user.id())
                    .await
                    .map_err(|e| {
                        ProcedureError::Failed(format!("could not create folder {path}: {e}"))
                    })?
                    .id(),
                ResolveState::Nothing => {
                    return Err(ProcedureError::Failed(format!("no such path: {path}")))
                }
            },
            Err(e) => return Err(ProcedureError::Failed(format!("resolve failed: {e}"))),
        };

        // API-key write-stamp (Ctx::stamp_tags): always include the key's
        // scope tags so a project-scoped key can't drop its own project tag
        // on a replace.
        let names = ctx.stamp_tags(input.tags);

        match FsNode::set_tags(db, node_id, &names, ctx.user.id()).await {
            Ok(node) => Ok(SetTagsOutput {
                path: node.path().as_str().to_string(),
                tags: node.tags().to_vec(),
            }),
            Err(FsError::NotFound(m)) => Err(ProcedureError::Failed(format!("not found: {m}"))),
            Err(e) => Err(ProcedureError::Failed(format!("set_tags failed: {e}"))),
        }
    }
}
