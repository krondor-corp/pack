//! `fs_ls` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::NodeSummary;

pub const NAME: &str = "fs_ls";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsLs {
    pub path: String,
}

impl crate::Method for FsLs {
    const NAME: &'static str = NAME;
    type Output = FsLsOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsLsOutput {
    pub path: String,
    pub entries: Vec<NodeSummary>,
}
