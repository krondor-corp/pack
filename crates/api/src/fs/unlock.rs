//! `fs_unlock` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "fs_unlock";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsUnlock {
    pub path: String,
}

impl crate::Method for FsUnlock {
    const NAME: &'static str = NAME;
    type Output = FsUnlockOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsUnlockOutput {
    pub path: String,
}
