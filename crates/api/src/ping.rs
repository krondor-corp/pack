//! `ping` shapes.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct PingInput {}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PingOutput {
    pub message: String,
    pub user: String,
}
