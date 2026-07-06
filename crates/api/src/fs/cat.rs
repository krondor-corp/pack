//! `fs_cat` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "fs_cat";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsCatInput {
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsCatOutput {
    pub path: String,
    pub kind: String,
    pub content: String,
    pub size_bytes: u64,
    pub truncated: bool,
    pub tags: Vec<String>,
    pub updated_at: String,
}
