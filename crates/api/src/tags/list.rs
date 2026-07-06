//! `list_tags` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::TagSummary;

pub const NAME: &str = "list_tags";

/// Marker type binding `NAME` to its typed input/output — the server
/// implements `Procedure` on this, clients call through it.
pub struct ListTags;

impl crate::Method for ListTags {
    const NAME: &'static str = NAME;
    type Input = ListTagsInput;
    type Output = ListTagsOutput;
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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
