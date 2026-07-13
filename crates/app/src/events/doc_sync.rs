use serde::Serialize;
use uuid::Uuid;

/// CRDT document-sync events, published by `fs::sync` as updates land so
/// every other live client of the document converges.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum DocSyncEvent {
    /// Full state for initial load (base64-encoded yrs state)
    State { node_id: Uuid, data: String },
    /// Incremental update from another client (base64-encoded yrs update)
    Update { node_id: Uuid, data: String },
}
