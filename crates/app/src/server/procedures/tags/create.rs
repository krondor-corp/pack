//! Tag introspection + mutation procedures, backed by `TagDefinition`.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::fs::tags::TagDefinition;
use pack_api::tags::{CreateTagInput, CreateTagOutput};

use crate::server::procedures::{schema_of, Ctx, Procedure, ProcedureError};

// ---------- create_tag ----------

pub struct CreateTag;

impl CreateTag {
    /// The wire name — sourced from `pack_api::method` so the server,
    /// CLI, and browser islands share one definition.
    pub const NAME: &'static str = pack_api::method::CREATE_TAG;
}

#[async_trait]
impl Procedure for CreateTag {
    type Input = CreateTagInput;
    type Output = CreateTagOutput;

    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn description(&self) -> &'static str {
        "Register a new tag. The name may be namespaced (e.g. 'project:pack' files it under the \
         'project' facet). Optional color (hex) and description. Fails if the name already exists."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "Tag name; may be 'namespace:value'." },
                "color": { "type": "string", "description": "Hex color like '#3b82f6'. Defaults to slate." },
                "description": { "type": "string" }
            },
            "required": ["name"],
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<CreateTagOutput>())
    }

    async fn run(
        &self,
        ctx: &Ctx<'_>,
        input: CreateTagInput,
    ) -> Result<CreateTagOutput, ProcedureError> {
        let name = input.name.trim();
        crate::fs::tags::parse(name)
            .map_err(|e| ProcedureError::InvalidParams(format!("invalid tag name: {e}")))?;

        let color = match input.color.as_deref().map(str::trim) {
            Some(c) if pack_api::tags::is_hex_color(c) => c.to_string(),
            _ => pack_api::tags::DEFAULT_COLOR.to_string(),
        };
        let description = input
            .description
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty());

        match TagDefinition::create(
            name,
            &color,
            description,
            ctx.user.id(),
            &ctx.state.database,
        )
        .await
        {
            Ok(tag) => Ok(CreateTagOutput {
                name: tag.name().to_string(),
                color: tag.color().to_string(),
            }),
            Err(e)
                if e.as_database_error()
                    .is_some_and(|d| d.is_unique_violation()) =>
            {
                Err(ProcedureError::Failed(format!(
                    "tag \"{name}\" already exists"
                )))
            }
            Err(e) => Err(ProcedureError::Internal(format!("create tag failed: {e}"))),
        }
    }
}
