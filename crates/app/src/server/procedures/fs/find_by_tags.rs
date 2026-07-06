//! pg-fs traversal and authoring procedures.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::FsNode;
use pack_api::fs::*;

use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

use crate::server::procedures::common::{fs_failed, node_summary};

// ---------- fs_find_by_tags ----------

pub struct FsFindByTags;

#[async_trait]
impl Procedure for FsFindByTags {
    type Input = FsFindByTagsInput;
    type Output = FsFindByTagsOutput;

    fn name(&self) -> &'static str {
        "fs_find_by_tags"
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
        let nodes = FsNode::find_by_tags(&ctx.state.database, &borrowed, ctx.user.id())
            .await
            .map_err(fs_failed)?;
        let entries = nodes.iter().map(node_summary).collect();
        Ok(FsFindByTagsOutput {
            tags: input.tags,
            entries,
        })
    }
}
