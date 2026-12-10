//! Long-running background services. Each implements [`crate::runtime::Service`]
//! and runs on a timer; there is no job queue.

pub mod chunk_cleanup;
pub mod index_drain;
