//! `fs_lock` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "fs_lock";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsLock {
    pub path: String,
}

impl crate::Method for FsLock {
    const NAME: &'static str = NAME;
    type Output = FsLockOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsLockOutput {
    pub path: String,
    /// When the lock took effect (kept from the first lock if already locked).
    pub locked_at: String,
}
