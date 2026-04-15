use askama::Template;
use axum::extract::State;
use axum::response::{Html, IntoResponse};

use crate::chat::ChatThreadManager;
use crate::http::auth::RequireUser;
use crate::http::html::chat::template::{RecentListTemplate, ThreadSummary};
use crate::state::AppState;

/// Fragment endpoint for the chat drawer's "recent chats" dropdown. Returns
/// raw rows (no outer wrapper) so the drawer can hx-get lazily on first open.
pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let manager = ChatThreadManager::new(state.database.clone());
    let threads = manager.list_threads(user.id()).await.unwrap_or_default();
    let summaries = threads
        .into_iter()
        .map(|t| ThreadSummary {
            id: t.id(),
            title: t.title().to_string(),
            updated_at: *t.updated_at(),
        })
        .collect();
    let html = RecentListTemplate { threads: summaries }
        .render()
        .unwrap_or_default();
    Html(html)
}
