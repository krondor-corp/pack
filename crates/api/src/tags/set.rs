//! `set_tags` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "set_tags";

/// Marker type binding `NAME` to its typed input/output — the server
/// implements `Procedure` on this, clients call through it.
pub struct SetTags;

impl crate::Method for SetTags {
    const NAME: &'static str = NAME;
    type Input = SetTagsInput;
    type Output = SetTagsOutput;
}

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
