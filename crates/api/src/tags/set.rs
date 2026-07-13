//! `set_tags` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "set_tags";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetTags {
    pub path: String,
    pub tags: Vec<String>,
}

impl crate::Method for SetTags {
    const NAME: &'static str = NAME;
    type Output = SetTagsOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetTagsOutput {
    pub path: String,
    pub tags: Vec<String>,
}
