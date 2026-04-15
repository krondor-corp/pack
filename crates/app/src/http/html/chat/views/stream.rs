//! Per-thread SSE stream. Three event names:
//! - `chat-refresh` — rendered message-list fragment, emitted on
//!   `MessageAppended` / `CompletionUpdated`. Client swaps the whole list.
//! - `chat-text-delta` — `{completion_id, delta}` JSON, emitted on
//!   `TextDelta`. Client appends `delta` to the streaming-placeholder node
//!   keyed by `completion_id`.
//! - `chat-thread-title` — OOB span updating the drawer row's title in
//!   place when the `thread_title` worker lands a new label.

use std::convert::Infallible;

use askama::Template;
use axum::extract::{Path, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::IntoResponse;
use axum::Extension;
use futures::stream::StreamExt;
use tokio::sync::watch;
use tokio_stream::wrappers::BroadcastStream;
use uuid::Uuid;

use crate::chat::ChatThreadManager;
use crate::database::Database;
use crate::events::{AppEvent, ChatEvent, Scope};
use crate::http::auth::RequireUser;
use crate::http::html::chat::template::{
    MessageListTemplate, MessageView, PartView, ThreadTitleFragmentTemplate,
};
use crate::state::AppState;

enum StreamItem {
    Refresh {
        db: Database,
        user_id: Uuid,
        thread_id: Uuid,
    },
    Delta {
        completion_id: Uuid,
        delta: String,
    },
    ThreadTitle {
        thread_id: Uuid,
        title: String,
    },
}

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(thread_id): Path<Uuid>,
    Extension(mut shutdown_rx): Extension<watch::Receiver<()>>,
) -> impl IntoResponse {
    let rx = state.events.subscribe();
    let user_id = user.id();
    let database = state.database.clone();

    // Terminate the stream when the shutdown signal fires. Without this the
    // BroadcastStream lives until the broadcast sender drops, blocking
    // `with_graceful_shutdown` on the http server. See T-053.
    let stream = BroadcastStream::new(rx)
        .take_until(async move {
            let _ = shutdown_rx.changed().await;
        })
        .filter_map(move |msg| {
            let database = database.clone();
            async move {
                let envelope = msg.ok()?;
                match &envelope.scope {
                    Scope::User(id) if *id != user_id => return None,
                    Scope::User(_) | Scope::Broadcast => {}
                }
                let chat_event = match &envelope.event {
                    AppEvent::Chat(ev) if ev.thread_id() == thread_id => ev.clone(),
                    _ => return None,
                };
                let item = match chat_event {
                    ChatEvent::TextDelta {
                        completion_id,
                        delta,
                        ..
                    } => StreamItem::Delta {
                        completion_id,
                        delta,
                    },
                    ChatEvent::ThreadTitleUpdated { title, .. } => {
                        StreamItem::ThreadTitle { thread_id, title }
                    }
                    ChatEvent::MessageAppended { .. } | ChatEvent::CompletionUpdated { .. } => {
                        StreamItem::Refresh {
                            db: database,
                            user_id,
                            thread_id,
                        }
                    }
                };
                Some(item)
            }
        });

    let stream = stream.then(|item| async move {
        let event = match item {
            StreamItem::Delta {
                completion_id,
                delta,
            } => {
                let payload = serde_json::json!({
                    "completion_id": completion_id,
                    "delta": delta,
                })
                .to_string();
                Event::default().event("chat-text-delta").data(payload)
            }
            StreamItem::ThreadTitle { thread_id, title } => {
                let html = ThreadTitleFragmentTemplate { thread_id, title }
                    .render()
                    .unwrap_or_default();
                Event::default().event("chat-thread-title").data(html)
            }
            StreamItem::Refresh {
                db,
                user_id,
                thread_id,
            } => {
                let manager = ChatThreadManager::new(db);
                let html = match manager.load_thread(thread_id, user_id).await {
                    Ok(loaded) => {
                        let messages = loaded
                            .messages
                            .iter()
                            .map(|m| MessageView {
                                role: m.role().as_str().to_string(),
                                parts: PartView::from_parts(m.parts()),
                                created_at: *m.created_at(),
                            })
                            .collect();
                        MessageListTemplate { messages }
                            .render()
                            .unwrap_or_default()
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "chat stream: load_thread failed");
                        String::new()
                    }
                };
                Event::default().event("chat-refresh").data(html)
            }
        };
        Ok::<Event, Infallible>(event)
    });

    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(std::time::Duration::from_secs(15))
            .text("ping"),
    )
}
