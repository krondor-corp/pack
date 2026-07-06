//! `set_tags` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "set_tags";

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
