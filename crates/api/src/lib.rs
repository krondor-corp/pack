//! Pack API — the shared wire shapes for the RPC (`/rpc`) and MCP (`/mcp`)
//! surfaces.
//!
//! Each procedure's typed `Input`/`Output` lives here so both the server
//! (`pack-app`, which executes the procedures) and clients (`pack-cli`, which
//! call them over JSON-RPC) depend on one type-checked contract. This crate
//! carries no execution logic and no `AppState` coupling — only data shapes.

pub mod auth;
pub mod documents;
pub mod search;
pub mod skills;
pub mod tags;
pub mod workspace;

use schemars::JsonSchema;
use serde::{de::DeserializeOwned, Serialize};

/// A wire method, implemented ON its input struct: the op's params, its
/// JSON-RPC name, and its output type are one compile-time contract. The
/// server implements `Procedure` (execution) on the same type; clients
/// call it directly — `call(&GetDocument { document }).await -> GetDocumentOutput`.
pub trait Method: Serialize + DeserializeOwned + Send {
    const NAME: &'static str;
    type Output: Serialize + DeserializeOwned + Send + JsonSchema;
}
