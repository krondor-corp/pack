//! Tag introspection + mutation procedures, backed by `TagDefinition`.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::tags::TagDefinition;
use pack_api::tags::{ListTagsInput, ListTagsOutput};

use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

use pack_api::tags::TagSummary;

// ---------- list_tags ----------

pub struct ListTags;

impl ListTags {
    /// The wire name — sourced from `pack_api::method` so the server,
    /// CLI, and browser islands share one definition.
    pub const NAME: &'static str = pack_api::method::LIST_TAGS;
}

#[async_trait]
impl Procedure for ListTags {
    type Input = ListTagsInput;
    type Output = ListTagsOutput;

    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn description(&self) -> &'static str {
        "List tag definitions with their metadata (id, name, color, description, timestamps). \
         Returns active tags by default, ordered by name. Set `include_archived=true` to also \
         return archived tags. Optional `prefix` filters results to names that start with the \
         given string (case-insensitive). Useful for discovering what tags exist before calling \
         `search_by_tags`."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "include_archived": {
                    "type": "boolean",
                    "default": false,
                    "description": "Include archived tags in the result. Defaults to false."
                },
                "prefix": {
                    "type": "string",
                    "description": "Case-insensitive name prefix filter. Empty string returns all tags."
                }
            },
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<ListTagsOutput>())
    }

    async fn run(
        &self,
        ctx: &Ctx<'_>,
        input: ListTagsInput,
    ) -> Result<ListTagsOutput, ProcedureError> {
        let db = &ctx.state.database;
        let tags = if input.include_archived {
            TagDefinition::list_including_archived(ctx.user.id(), db).await
        } else {
            TagDefinition::list(ctx.user.id(), db).await
        }
        .map_err(|e| ProcedureError::Internal(format!("database query failed: {e}")))?;

        let prefix = input.prefix.map(|p| p.to_lowercase());
        let tags = tags
            .iter()
            .filter(|t| match prefix.as_deref() {
                Some(p) if !p.is_empty() => t.name().to_lowercase().starts_with(p),
                _ => true,
            })
            .map(TagSummary::from)
            .collect();

        Ok(ListTagsOutput { tags })
    }
}
