//! Tag introspection + mutation procedures, backed by `TagDefinition`.

use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::tags::{
    CreateTagInput, CreateTagOutput, GetTagsInput, GetTagsOutput, ListTagsInput, ListTagsOutput,
    SetTagsInput, SetTagsOutput, TagSummary,
};
use pack_core::database::models::{FsError, FsNode, ResolveState, TagDefinition};
use pack_core::database::types::FsPath;

use super::{schema_of, Ctx, Procedure, ProcedureError};

fn tag_summary(t: &TagDefinition) -> TagSummary {
    TagSummary {
        id: t.id().to_string(),
        name: t.name().to_string(),
        color: t.color().to_string(),
        description: t.description().map(str::to_string),
        archived_at: t.archived_at().map(|d| d.to_rfc3339()),
        created_at: t.created_at().to_rfc3339(),
        updated_at: t.updated_at().to_rfc3339(),
    }
}

// ---------- list_tags ----------

pub struct ListTags;

#[async_trait]
impl Procedure for ListTags {
    type Input = ListTagsInput;
    type Output = ListTagsOutput;

    fn name(&self) -> &'static str {
        "list_tags"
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
            .map(tag_summary)
            .collect();

        Ok(ListTagsOutput { tags })
    }
}

// ---------- create_tag ----------

pub struct CreateTag;

#[async_trait]
impl Procedure for CreateTag {
    type Input = CreateTagInput;
    type Output = CreateTagOutput;

    fn name(&self) -> &'static str {
        "create_tag"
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
        pack_core::tags::parse(name)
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

// ---------- get_tags ----------

pub struct GetTags;

#[async_trait]
impl Procedure for GetTags {
    type Input = GetTagsInput;
    type Output = GetTagsOutput;

    fn name(&self) -> &'static str {
        "get_tags"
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

// ---------- set_tags ----------

pub struct SetTags;

#[async_trait]
impl Procedure for SetTags {
    type Input = SetTagsInput;
    type Output = SetTagsOutput;

    fn name(&self) -> &'static str {
        "set_tags"
    }

    fn description(&self) -> &'static str {
        "Replace the tag set on a document OR folder by path. Tagging a folder is inherited by \
         every document inside it (recursively) — searches and tag lookups match descendants \
         automatically, and they can still carry their own tags too. Pass the FULL intended tag \
         set on every call — this REPLACES the target's own tags rather than appending. To add a \
         tag while keeping existing ones, call `get_tags` first and pass the merged set."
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
