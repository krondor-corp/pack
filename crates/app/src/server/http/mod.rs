//! HTTP entrypoints: page routes, auth flows, the /rpc + /mcp transports,
//! and the skills discovery index. Assembled into one router by
//! `server::build_router`.

pub mod auth;
pub mod health;
pub mod html;
pub mod mcp;
pub mod rpc;
pub mod skills;
