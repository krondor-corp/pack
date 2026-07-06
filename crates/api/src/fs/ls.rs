//! `fs_ls` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::NodeSummary;

pub const NAME: &str = "fs_ls";

/// Marker type binding `NAME` to its typed input/output — the server
/// implements `Procedure` on this, clients call through it.
pub struct FsLs;

impl crate::Method for FsLs {
    const NAME: &'static str = NAME;
    type Input = FsLsInput;
    type Output = FsLsOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsLsInput {
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsLsOutput {
    pub path: String,
    pub entries: Vec<NodeSummary>,
}
