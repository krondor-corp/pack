//! Domain events: one file per event area, registered in [`AppEvent`] below.
//! Subjects publish facts onto the [`EventBus`]; delivery (server/sse)
//! subscribes and filters by [`Scope`].

mod bus;
pub mod doc_sync;

pub use bus::{Envelope, EventBus};
pub use doc_sync::DocSyncEvent;

use serde::Serialize;
use uuid::Uuid;

/// Who an event is for. SSE streams drop envelopes outside the session's scope.
#[derive(Debug, Clone)]
pub enum Scope {
    User(Uuid),
    Broadcast,
}

/// The registry of event areas. Two-level serde tagging gives the wire shape
/// `{ "domain": "DocSync", "event": { "type": "Update", ... } }` — add a new
/// area by adding a file + a variant here.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "domain", content = "event")]
pub enum AppEvent {
    DocSync(DocSyncEvent),
}
