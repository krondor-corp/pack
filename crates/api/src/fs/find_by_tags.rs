//! `fs_find_by_tags` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::NodeSummary;

pub const NAME: &str = "fs_find_by_tags";

/// Marker type binding `NAME` to its typed input/output — the server
/// implements `Procedure` on this, clients call through it.
pub struct FsFindByTags;

impl crate::Method for FsFindByTags {
    const NAME: &'static str = NAME;
    type Input = FsFindByTagsInput;
    type Output = FsFindByTagsOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsFindByTagsInput {
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsFindByTagsOutput {
    pub tags: Vec<String>,
    pub entries: Vec<NodeSummary>,
}
