//! pack-wasm: Pack's browser code plus the shared CRDT engine.
//!
//! Two halves, split by the `islands` feature:
//!
//! - [`crdt`] — a thin `yrs` wrapper. Always compiled; the server links it
//!   natively (`crates/app/src/sync/`) so both ends of the document-sync
//!   protocol share one implementation. Its wasm `CrdtDoc` bindings live in
//!   `crdt::bindings` (islands builds only).
//! - [`islands`] — the Yew widgets mounted into server-rendered pages, plus
//!   the `/rpc` client. Browser-only; built by `make wasm` with
//!   `--features islands` into the single `static/wasm/pack_wasm` bundle.
pub mod crdt;

#[cfg(feature = "islands")]
pub mod islands;
