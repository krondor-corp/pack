//! `fs_stat` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "fs_stat";

/// Marker type binding `NAME` to its typed input/output — the server
/// implements `Procedure` on this, clients call through it.
pub struct FsStat;

impl crate::Method for FsStat {
    const NAME: &'static str = NAME;
    type Input = FsStatInput;
    type Output = FsStatOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsStatInput {
    pub path: String,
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
    pub created_at: String,
    pub updated_at: String,
}
