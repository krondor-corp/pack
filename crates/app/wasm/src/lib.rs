//! pack-wasm: Pack's browser code plus the shared CRDT engine.
//!
//! - [`crdt`] — a thin `yrs` wrapper. Always compiled; the server links it
//!   natively (`crates/app/src/fs/sync/`) and the workspace's editor uses it
//!   in the browser, so both ends of document sync share one implementation.
//! - [`model`] — the workspace's decisions (routes, tree rules, save
//!   queue), free of the DOM. Always compiled, so `cargo test` covers it.
//! - [`islands`] and `workspace` — the Yew code, plus the `/rpc` client.
//!   Browser-only; built by `make wasm` with `--features islands` into the
//!   single `static/wasm/pack_wasm` bundle.
pub mod crdt;
pub mod model;

#[cfg(feature = "islands")]
pub mod islands;

#[cfg(feature = "islands")]
mod workspace;
