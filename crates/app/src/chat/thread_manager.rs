use serde_json::json;
use uuid::Uuid;

use crate::database::models::{
    ChatCompletion, ChatError, ChatMessage, ChatMessageRole, ChatThread, ContentPart,
};
use crate::database::Database;
use crate::events::{AppEvent, ChatEvent, Envelope, EventBus, Scope};

#[derive(Debug, Clone)]
pub struct LoadedThread {
    pub thread: ChatThread,
    pub messages: Vec<ChatMessage>,
}

#[derive(Debug, Clone)]
pub struct ChatThreadManager {
    db: Database,
    events: Option<EventBus>,
}

impl ChatThreadManager {
    pub fn new(db: Database) -> Self {
        Self { db, events: None }
    }

    pub fn with_events(db: Database, events: EventBus) -> Self {
        Self {
            db,
            events: Some(events),
        }
    }

    fn publish_message(&self, user_id: Uuid, thread_id: Uuid, message_id: Uuid) {
        if let Some(bus) = &self.events {
            bus.publish(Envelope {
                scope: Scope::User(user_id),
                event: AppEvent::Chat(ChatEvent::MessageAppended {
                    thread_id,
                    message_id,
                }),
            });
        }
    }

    pub async fn create_thread(&self, user_id: Uuid) -> Result<ChatThread, ChatError> {
        ChatThread::create(user_id, &self.db)
            .await
            .map_err(ChatError::from)
    }

    pub async fn list_threads(&self, user_id: Uuid) -> Result<Vec<ChatThread>, ChatError> {
        ChatThread::list_for_user(user_id, &self.db)
            .await
            .map_err(ChatError::from)
    }

    pub async fn load_thread(
        &self,
        thread_id: Uuid,
        user_id: Uuid,
    ) -> Result<LoadedThread, ChatError> {
        let thread = ChatThread::find_by_id(thread_id, &self.db)
            .await?
            .ok_or(ChatError::ThreadNotFound(thread_id))?;
        if thread.user_id() != user_id {
            return Err(ChatError::Forbidden("thread belongs to another user"));
        }
        let messages = ChatMessage::list_for_thread(thread_id, &self.db).await?;
        Ok(LoadedThread { thread, messages })
    }

    /// Persist a user message and the accompanying pending `ChatCompletion`
    /// that the runner will pick up. Returns both rows so the caller can
    /// invoke the runner with `completion.id()`.
    ///
    /// Phase 1: the two inserts are sequential (no transaction). An orphan
    /// user message with no completion is survivable — the UI still renders
    /// it and the user can retry.
    pub async fn send_user_message(
        &self,
        thread_id: Uuid,
        user_id: Uuid,
        text: String,
        model: &str,
    ) -> Result<(ChatMessage, ChatCompletion), ChatError> {
        let thread = ChatThread::find_by_id(thread_id, &self.db)
            .await?
            .ok_or(ChatError::ThreadNotFound(thread_id))?;
        if thread.user_id() != user_id {
            return Err(ChatError::Forbidden("thread belongs to another user"));
        }
        let parts = vec![ContentPart::text(text)];
        let message =
            ChatMessage::append(thread_id, None, ChatMessageRole::User, parts, &self.db).await?;
        self.publish_message(user_id, thread_id, message.id());
        let completion = ChatCompletion::create(
            thread_id,
            model,
            json!({ "trigger_message_id": message.id() }),
            &self.db,
        )
        .await?;
        Ok((message, completion))
    }
}
