//! `fs_cat` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "fs_cat";

/// Marker type binding `NAME` to its typed input/output — the server
/// implements `Procedure` on this, clients call through it.
pub struct FsCat;

impl crate::Method for FsCat {
    const NAME: &'static str = NAME;
    type Input = FsCatInput;
    type Output = FsCatOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsCatInput {
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsCatOutput {
    pub path: String,
    pub kind: String,
    pub content: String,
    pub size_bytes: u64,
    pub truncated: bool,
    pub tags: Vec<String>,
    pub updated_at: String,
}
