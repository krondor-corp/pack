use tokio::sync::broadcast;

use super::{AppEvent, Scope};

/// A scoped event ready for delivery.
#[derive(Debug, Clone)]
pub struct Envelope {
    pub scope: Scope,
    pub event: AppEvent,
}

/// Broadcast channel subjects publish domain facts onto; delivery layers
/// (server/sse) subscribe and filter by scope.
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
