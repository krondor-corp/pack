use askama::Template;
use axum::extract::{Query, State};
use axum::response::{Html, IntoResponse};
use serde::Deserialize;
use uuid::Uuid;

use crate::auth::UserListItem;
use crate::fs::index::IndexStats;
use crate::server::http::auth::RequireAdmin;
use crate::server::http::html::index_status::{self, PendingRow};
use crate::server::http::html::{is_htmx, wrap_bare};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct IndexingFilter {
    user_id: Option<Uuid>,
}

#[derive(Template)]
#[template(path = "pages/admin/jobs.html")]
struct AdminIndexingTemplate {
    stats: IndexStats,
    pending: Vec<PendingRow>,
    error: Option<String>,
    users: Vec<UserOption>,
    selected_user: Option<Uuid>,
}

struct UserOption {
    id: Uuid,
    email: String,
    selected: bool,
}

/// GET /_admin/jobs — index status across every user, or one of them.
/// Shows paths and failure messages only, never document content.
pub async fn handler(
    RequireAdmin(_admin): RequireAdmin,
    State(state): State<AppState>,
    Query(filter): Query<IndexingFilter>,
    request: axum::http::Request<axum::body::Body>,
) -> impl IntoResponse {
    let selected_user = filter.user_id;
    let (stats, pending, error) = index_status::load(&state.database, selected_user).await;

    let users = crate::auth::User::list(&state.database)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|u: UserListItem| UserOption {
            id: u.id(),
            email: u.email().to_string(),
            selected: Some(u.id()) == selected_user,
        })
        .collect();

    let tmpl = AdminIndexingTemplate {
        stats,
        pending,
        error,
        users,
        selected_user,
    };
    let html = tmpl.render().unwrap_or_default();

    if is_htmx(&request) {
        return Html(html).into_response();
    }
    Html(wrap_bare("Admin · Indexing", html)).into_response()
}
