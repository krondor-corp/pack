use askama::Template;
use axum::extract::State;
use axum::response::{Html, IntoResponse};

use crate::chat::ChatThreadManager;
use crate::http::auth::RequireUser;
use crate::http::html::chat::template::{IndexTemplate, ThreadSummary};
use crate::http::html::{is_htmx, wrap};
use crate::state::AppState;

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    request: axum::http::Request<axum::body::Body>,
) -> impl IntoResponse {
    let manager = ChatThreadManager::new(state.database.clone());
    let threads = manager.list_threads(user.id()).await.unwrap_or_default();
    let summaries: Vec<ThreadSummary> = threads
        .into_iter()
        .map(|t| ThreadSummary {
            id: t.id(),
            title: t.title().to_string(),
            updated_at: *t.updated_at(),
        })
        .collect();

    let html = IndexTemplate { threads: summaries }
        .render()
        .unwrap_or_default();
    if is_htmx(&request) {
        return Html(html).into_response();
    }
    Html(wrap("Chat", html, user.is_admin())).into_response()
}
