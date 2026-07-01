//! Tag procedure shapes.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One tag definition row.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TagSummary {
    pub id: String,
    pub name: String,
    pub color: String,
    pub description: Option<String>,
    pub archived_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

// ---------- list_tags ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListTagsInput {
    #[serde(default)]
    pub include_archived: bool,
    #[serde(default)]
    pub prefix: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ListTagsOutput {
    pub tags: Vec<TagSummary>,
}

// ---------- set_tags ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetTagsInput {
    pub path: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetTagsOutput {
    pub path: String,
    pub tags: Vec<String>,
}

// ---------- get_tags ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetTagsInput {
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GetTagsOutput {
    pub path: String,
    /// The node's own (directly-assigned) tags.
    pub tags: Vec<String>,
    /// Own tags plus tags inherited from ancestor folders.
    pub effective_tags: Vec<String>,
}

// ---------- create_tag ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateTagInput {
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CreateTagOutput {
    pub name: String,
    pub color: String,
}
