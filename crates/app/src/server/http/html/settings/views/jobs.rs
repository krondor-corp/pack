use askama::Template;
use axum::extract::State;
use axum::response::{Html, IntoResponse};

use crate::fs::index::IndexStats;
use crate::server::http::auth::RequireUser;
use crate::server::http::html::index_status::{self, PendingRow};
use crate::server::http::html::{is_htmx, wrap_bare};
use crate::state::AppState;

#[derive(Template)]
#[template(path = "pages/settings/jobs.html")]
struct SettingsIndexingTemplate {
    stats: IndexStats,
    pending: Vec<PendingRow>,
    error: Option<String>,
}

/// GET /settings/jobs — index status for the caller's own documents.
pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    request: axum::http::Request<axum::body::Body>,
) -> impl IntoResponse {
    let (stats, pending, error) = index_status::load(&state.database, Some(user.id())).await;

    let tmpl = SettingsIndexingTemplate {
        stats,
        pending,
        error,
    };
    let html = tmpl.render().unwrap_or_default();

    if is_htmx(&request) {
        return Html(html).into_response();
    }
    Html(wrap_bare("Settings · Indexing", html)).into_response()
}
