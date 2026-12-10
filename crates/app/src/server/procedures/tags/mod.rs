//! Tag procedures: registry listing/creation + reading a node's tags.
//! Setting them is `update_document`.

pub mod create;
pub mod get;
pub mod list;

use pack_api::tags::TagSummary;

use crate::fs::tags::TagDefinition;

/// The wire summary for a tag — the tag procedures' view of `TagDefinition`.
impl From<&TagDefinition> for TagSummary {
    fn from(t: &TagDefinition) -> Self {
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
}
