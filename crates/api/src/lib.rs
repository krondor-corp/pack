//! Pack API — the shared wire shapes for the RPC (`/rpc`) and MCP (`/mcp`)
//! surfaces.
//!
//! Each procedure's typed `Input`/`Output` lives here so both the server
//! (`pack-app`, which executes the procedures) and clients (`pack-cli`, which
//! call them over JSON-RPC) depend on one type-checked contract. This crate
//! carries no execution logic and no `AppState` coupling — only data shapes.

pub mod fs;
pub mod ping;
pub mod search;
pub mod tags;

use serde::{de::DeserializeOwned, Serialize};

/// A wire method: one op's JSON-RPC name and typed input/output, bound
/// together as a single compile-time contract. Each op module defines a
/// marker type implementing this; the server hangs its `Procedure`
/// (execution) off it, and clients use it for typed calls — neither side
/// can drift from the contract or from each other.
pub trait Method {
    const NAME: &'static str;
    type Input: Serialize + DeserializeOwned + Send;
    type Output: Serialize + DeserializeOwned + Send;
}
