//! `ping` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "ping";

/// Marker type binding `NAME` to its typed input/output — the server
/// implements `Procedure` on this, clients call through it.
pub struct Ping;

impl crate::Method for Ping {
    const NAME: &'static str = NAME;
    type Input = PingInput;
    type Output = PingOutput;
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct PingInput {}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PingOutput {
    pub message: String,
    pub user: String,
}
