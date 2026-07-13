//! `list_tags` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::TagSummary;

pub const NAME: &str = "list_tags";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ListTags {
    #[serde(default)]
    pub include_archived: bool,
    #[serde(default)]
    pub prefix: Option<String>,
}

impl crate::Method for ListTags {
    const NAME: &'static str = NAME;
    type Output = ListTagsOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ListTagsOutput {
    pub tags: Vec<TagSummary>,
}
