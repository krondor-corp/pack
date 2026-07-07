use serde::Serialize;
use tokio::sync::broadcast;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub enum Scope {
    User(Uuid),
    Broadcast,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "domain", content = "event")]
pub enum AppEvent {
    DocSync(DocSyncEvent),
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum DocSyncEvent {
    /// Full state for initial load (base64-encoded yrs state)
    State { node_id: Uuid, data: String },
    /// Incremental update from another client (base64-encoded yrs update)
    Update { node_id: Uuid, data: String },
}

#[derive(Debug, Clone)]
pub struct Envelope {
    pub scope: Scope,
    pub event: AppEvent,
}

#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<Envelope>,
}

impl std::fmt::Debug for EventBus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventBus")
            .field("subscribers", &self.tx.receiver_count())
            .finish()
    }
}

impl EventBus {
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity);
        Self { tx }
    }

    pub fn publish(&self, envelope: Envelope) {
        let _ = self.tx.send(envelope);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Envelope> {
        self.tx.subscribe()
    }
}
