//! `fs_write` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "fs_write";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsWrite {
    pub path: String,
    pub content: String,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub overwrite: bool,
}

impl crate::Method for FsWrite {
    const NAME: &'static str = NAME;
    type Output = FsWriteOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsWriteOutput {
    pub path: String,
    pub node_id: String,
    pub size_bytes: u64,
    pub tags: Vec<String>,
    pub indexing: String,
}
