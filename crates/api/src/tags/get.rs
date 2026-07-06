//! `get_tags` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "get_tags";

/// Marker type binding `NAME` to its typed input/output — the server
/// implements `Procedure` on this, clients call through it.
pub struct GetTags;

impl crate::Method for GetTags {
    const NAME: &'static str = NAME;
    type Input = GetTagsInput;
    type Output = GetTagsOutput;
}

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
