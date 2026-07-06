//! `create_tag` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "create_tag";

/// Marker type binding `NAME` to its typed input/output — the server
/// implements `Procedure` on this, clients call through it.
pub struct CreateTag;

impl crate::Method for CreateTag {
    const NAME: &'static str = NAME;
    type Input = CreateTagInput;
    type Output = CreateTagOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateTagInput {
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CreateTagOutput {
    pub name: String,
    pub color: String,
}
