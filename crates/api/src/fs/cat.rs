//! `fs_cat` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "fs_cat";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsCat {
    pub path: String,
}

impl crate::Method for FsCat {
    const NAME: &'static str = NAME;
    type Output = FsCatOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsCatOutput {
    pub path: String,
    pub kind: String,
    pub content: String,
    pub size_bytes: u64,
    pub truncated: bool,
    pub tags: Vec<String>,
    /// True when the document is locked against edits/deletion (`fs_lock`).
    pub locked: bool,
    pub updated_at: String,
}
