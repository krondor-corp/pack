//! `fs_edit` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "fs_edit";

/// Marker type binding `NAME` to its typed input/output — the server
/// implements `Procedure` on this, clients call through it.
pub struct FsEdit;

impl crate::Method for FsEdit {
    const NAME: &'static str = NAME;
    type Input = FsEditInput;
    type Output = FsEditOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsEditInput {
    pub path: String,
    pub old_str: String,
    pub new_str: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsEditOutput {
    pub path: String,
    pub node_id: String,
    pub old_size_bytes: u64,
    pub new_size_bytes: u64,
    pub indexing: String,
}
