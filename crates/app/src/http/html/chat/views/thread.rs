use askama::Template;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Redirect, Response};
use uuid::Uuid;

use crate::chat::ChatThreadManager;
use crate::database::models::ChatError;
use crate::http::auth::RequireUser;
use crate::http::html::chat::template::{
    MessageListTemplate, MessageView, PartView, ThreadTemplate,
};
use crate::http::html::{is_htmx, wrap};
use crate::state::AppState;

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(thread_id): Path<Uuid>,
    request: axum::http::Request<axum::body::Body>,
) -> Response {
    let manager = ChatThreadManager::new(state.database.clone());
    let loaded = match manager.load_thread(thread_id, user.id()).await {
        Ok(l) => l,
        Err(ChatError::ThreadNotFound(_)) | Err(ChatError::Forbidden(_)) => {
            return Redirect::to("/chat").into_response();
        }
        Err(e) => {
            tracing::error!(error = %e, "load_thread failed");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };

    let messages = loaded
        .messages
        .iter()
        .map(|m| MessageView {
            role: m.role().as_str().to_string(),
            parts: PartView::from_parts(m.parts()),
            created_at: *m.created_at(),
        })
        .collect();

    let tmpl = ThreadTemplate {
        thread_id: loaded.thread.id(),
        title: loaded.thread.title().to_string(),
        messages,
    };
    let html = tmpl.render().unwrap_or_default();

    if is_htmx(&request) {
        return Html(html).into_response();
    }
    Html(wrap(loaded.thread.title(), html, user.is_admin())).into_response()
}

/// Returns just the `<ol>` message list fragment. Used by the SSE stream
/// handler to push fresh HTML on every chat event, and available as a
/// plain endpoint at `GET /chat/:thread_id/messages` for polling fallbacks.
pub async fn list_fragment(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(thread_id): Path<Uuid>,
) -> Response {
    let manager = ChatThreadManager::new(state.database.clone());
    let loaded = match manager.load_thread(thread_id, user.id()).await {
        Ok(l) => l,
        Err(ChatError::ThreadNotFound(_)) | Err(ChatError::Forbidden(_)) => {
            return StatusCode::NOT_FOUND.into_response();
        }
        Err(e) => {
            tracing::error!(error = %e, "load_thread failed");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let messages = loaded
        .messages
        .iter()
        .map(|m| MessageView {
            role: m.role().as_str().to_string(),
            parts: PartView::from_parts(m.parts()),
            created_at: *m.created_at(),
        })
        .collect();
    let tmpl = MessageListTemplate { messages };
    Html(tmpl.render().unwrap_or_default()).into_response()
}
