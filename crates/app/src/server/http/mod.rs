//! HTTP entrypoints: page routes, auth flows, and the /rpc + /mcp
//! transports. Assembled into one router by `server::build_router`.

pub mod auth;
pub mod health;
pub mod html;
pub mod mcp;
pub mod rpc;
