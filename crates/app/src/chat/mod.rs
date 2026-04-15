//! Chat domain. Owns thread/message writes so invariants like "one active
//! completion per thread" stay enforceable. Phase 1 also owns the completion
//! runner (`engine`) and the rig adapter.
pub mod adapter;
pub mod engine;
mod thread_manager;

pub use adapter::{AssistantTurn, StopReason};
pub use engine::{CompletionRunner, RunnerError};
pub use thread_manager::{ChatThreadManager, LoadedThread};
