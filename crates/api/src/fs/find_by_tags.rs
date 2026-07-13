//! `fs_find_by_tags` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::NodeSummary;

pub const NAME: &str = "fs_find_by_tags";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsFindByTags {
    pub tags: Vec<String>,
}

impl crate::Method for FsFindByTags {
    const NAME: &'static str = NAME;
    type Output = FsFindByTagsOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsFindByTagsOutput {
    pub tags: Vec<String>,
    pub entries: Vec<NodeSummary>,
}
