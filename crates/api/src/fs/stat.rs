//! `fs_stat` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "fs_stat";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsStat {
    pub path: String,
}

impl crate::Method for FsStat {
    const NAME: &'static str = NAME;
    type Output = FsStatOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsStatOutput {
    pub path: String,
    pub kind: String,
    pub size_bytes: Option<u64>,
    /// Own (directly-assigned) tags.
    pub tags: Vec<String>,
    /// Own tags plus tags inherited from ancestor folders.
    pub effective_tags: Vec<String>,
    /// True when the document is locked against edits/deletion (`fs_lock`).
    pub locked: bool,
    pub created_at: String,
    pub updated_at: String,
}
