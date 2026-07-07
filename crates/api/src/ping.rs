//! `ping` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "ping";

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Ping {}

impl crate::Method for Ping {
    const NAME: &'static str = NAME;
    type Output = PingOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PingOutput {
    pub message: String,
    pub user: String,
}
