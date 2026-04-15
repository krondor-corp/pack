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
    Chat(ChatEvent),
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum DocSyncEvent {
    /// Full state for initial load (base64-encoded yrs state)
    State { node_id: Uuid, data: String },
    /// Incremental update from another client (base64-encoded yrs update)
    Update { node_id: Uuid, data: String },
}

/// Chat lifecycle events. Fired by the `CompletionRunner` after each
/// DB mutation so the UI can refresh without polling.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum ChatEvent {
    /// A new `ChatMessage` row landed.
    MessageAppended { thread_id: Uuid, message_id: Uuid },
    /// A `ChatCompletion` row transitioned status (Running / Succeeded / Failed).
    CompletionUpdated {
        thread_id: Uuid,
        completion_id: Uuid,
        status: String,
    },
    /// Streaming text delta for the assistant message currently being
    /// generated inside `completion_id`. Emitted by the runner as each
    /// chunk arrives from the model; clients append to a placeholder
    /// keyed by `completion_id` (no message row exists yet). The final
    /// `MessageAppended` event supersedes the placeholder.
    TextDelta {
        thread_id: Uuid,
        completion_id: Uuid,
        delta: String,
    },
    /// `chat_thread.title` changed (e.g. the `thread_title` worker landed
    /// its Haiku-generated title). Drawer rows swap their label in place.
    ThreadTitleUpdated { thread_id: Uuid, title: String },
}

impl ChatEvent {
    pub fn thread_id(&self) -> Uuid {
        match self {
            ChatEvent::MessageAppended { thread_id, .. }
            | ChatEvent::CompletionUpdated { thread_id, .. }
            | ChatEvent::TextDelta { thread_id, .. }
            | ChatEvent::ThreadTitleUpdated { thread_id, .. } => *thread_id,
        }
    }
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
