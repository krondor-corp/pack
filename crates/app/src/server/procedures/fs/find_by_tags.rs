//! pg-fs traversal and authoring procedures.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::FsNode;
use pack_api::fs::*;

use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

// ---------- fs_find_by_tags ----------

pub struct FsFindByTags;

impl FsFindByTags {
    /// The wire name — sourced from `pack_api::method` so the server,
    /// CLI, and browser islands share one definition.
    pub const NAME: &'static str = pack_api::method::FS_FIND_BY_TAGS;
}

#[async_trait]
impl Procedure for FsFindByTags {
    type Input = FsFindByTagsInput;
    type Output = FsFindByTagsOutput;

    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn description(&self) -> &'static str {
        "List documents whose tag set overlaps ANY of the given tags. Tags must be canonical \
         (e.g. 'email', 'user:<uuid>'). Returns matching paths with their full tag sets."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "tags": { "type": "array", "items": { "type": "string" }, "minItems": 1 }
            },
            "required": ["tags"],
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<FsFindByTagsOutput>())
    }

    async fn run(
        &self,
        ctx: &Ctx<'_>,
        input: FsFindByTagsInput,
    ) -> Result<FsFindByTagsOutput, ProcedureError> {
        if input.tags.is_empty() {
            return Err(ProcedureError::InvalidParams(
                "tags must be non-empty".into(),
            ));
        }
        let borrowed: Vec<&str> = input.tags.iter().map(String::as_str).collect();
        let nodes = FsNode::find_by_tags(&ctx.state.database, &borrowed, ctx.user.id()).await?;
        let entries = nodes.iter().map(NodeSummary::from).collect();
        Ok(FsFindByTagsOutput {
            tags: input.tags,
            entries,
        })
    }
}
