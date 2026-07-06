//! `list_tags` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::TagSummary;

pub const NAME: &str = "list_tags";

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
