//! `fs_rm` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "fs_rm";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsRmInput {
    pub path: String,
    #[serde(default)]
    pub recursive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsRmOutput {
    pub path: String,
    pub removed: bool,
    pub chunks: String,
}
