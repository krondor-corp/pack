//! `fs_rm` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "fs_rm";

/// Marker type binding `NAME` to its typed input/output — the server
/// implements `Procedure` on this, clients call through it.
pub struct FsRm;

impl crate::Method for FsRm {
    const NAME: &'static str = NAME;
    type Input = FsRmInput;
    type Output = FsRmOutput;
}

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
