//! Tag introspection + mutation procedures, backed by `TagDefinition`.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::FsNode;
use crate::fs::FsPath;
use pack_api::tags::{GetTagsInput, GetTagsOutput};

use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

// ---------- get_tags ----------

pub struct GetTags;

impl GetTags {
    /// The wire name — sourced from `pack_api::method` so the server,
    /// CLI, and browser islands share one definition.
    pub const NAME: &'static str = pack_api::method::GET_TAGS;
}

#[async_trait]
impl Procedure for GetTags {
    type Input = GetTagsInput;
    type Output = GetTagsOutput;

    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn description(&self) -> &'static str {
        "Read the tags on a document or folder by path: its own (directly-assigned) tags and its \
         effective tags (own plus any inherited from ancestor folders). Non-existent / virtual \
         paths return empty own tags."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path of the document or folder." }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<GetTagsOutput>())
    }

    async fn run(
        &self,
        ctx: &Ctx<'_>,
        input: GetTagsInput,
    ) -> Result<GetTagsOutput, ProcedureError> {
        let db = &ctx.state.database;
        let path = FsPath::new(&input.path)
            .map_err(|e| ProcedureError::InvalidParams(format!("invalid path: {e}")))?;

        let (tags, effective_tags) = match FsNode::resolve(db, &path, ctx.user.id()).await {
            Ok(res) => match res.node {
                Some(n) => (n.tags().to_vec(), n.effective_tags().to_vec()),
                // Virtual folders have no row (no own tags) but their
                // descendants DO inherit ancestor-folder tags — report them.
                None => {
                    let inherited = FsNode::inherited_tag_names(db, &path, ctx.user.id())
                        .await
                        .map_err(|e| ProcedureError::Internal(format!("tag lookup failed: {e}")))?;
                    (Vec::new(), inherited)
                }
            },
            Err(e) => return Err(ProcedureError::Failed(format!("resolve failed: {e}"))),
        };

        Ok(GetTagsOutput {
            path: path.as_str().to_string(),
            tags,
            effective_tags,
        })
    }
}
