// Subject-matter modules: each owns its models, queries, and domain logic.
pub mod auth;
pub mod fs;
pub mod profiles;
pub mod skills;

// Infrastructure.
pub mod ai_ml;
pub mod config;
pub mod db;
pub mod events;
pub mod runtime;
pub mod state;
pub mod tasks;
pub(crate) mod version;

// Delivery: the HTTP server (router, pages, /rpc + /mcp transports, SSE).
pub mod server;
