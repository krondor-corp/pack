use askama::Template;
use axum::extract::State;
use axum::response::{Html, IntoResponse};

use pack_core::database::models::FsNode;

use crate::database::models::{User, UserListItem};
use crate::http::auth::RequireAdmin;
use crate::http::html::{is_htmx, wrap_bare};
use crate::state::AppState;

#[derive(Template)]
#[template(path = "pages/admin/dashboard.html")]
struct AdminDashboardTemplate {
    users: Vec<UserListItem>,
    user_count: i64,
    file_count: i64,
    current_user_id: String,
}

pub async fn handler(
    RequireAdmin(user): RequireAdmin,
    State(state): State<AppState>,
    request: axum::http::Request<axum::body::Body>,
) -> impl IntoResponse {
    let users = User::list(&state.database).await.unwrap_or_default();
    let user_count = User::count(&state.database).await.unwrap_or(0);
    let file_count = FsNode::dump(&state.database)
        .await
        .map(|nodes| nodes.len() as i64)
        .unwrap_or(0);

    let tmpl = AdminDashboardTemplate {
        users,
        user_count,
        file_count,
        current_user_id: user.id().to_string(),
    };
    let html = tmpl.render().unwrap_or_default();

    if is_htmx(&request) {
        return Html(html).into_response();
    }
    Html(wrap_bare("Admin", html)).into_response()
}
