//! `fs_edit` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "fs_edit";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsEdit {
    pub path: String,
    pub old_str: String,
    pub new_str: String,
}

impl crate::Method for FsEdit {
    const NAME: &'static str = NAME;
    type Output = FsEditOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsEditOutput {
    pub path: String,
    pub node_id: String,
    pub old_size_bytes: u64,
    pub new_size_bytes: u64,
    pub indexing: String,
}
