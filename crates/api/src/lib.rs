//! Pack API — the shared wire shapes for the RPC (`/rpc`) and MCP (`/mcp`)
//! surfaces.
//!
//! Each procedure's typed `Input`/`Output` lives here so both the server
//! (`pack-app`, which executes the procedures) and clients (`pack-cli`, which
//! call them over JSON-RPC) depend on one type-checked contract. This crate
//! carries no execution logic and no `AppState` coupling — only data shapes.

pub mod fs;
pub mod method;
pub mod ping;
pub mod search;
pub mod tags;
