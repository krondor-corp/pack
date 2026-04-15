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
    pending_count: usize,
    file_count: i64,
    current_user_id: String,
}

#[derive(Template)]
#[template(path = "partials/admin/user_row.html")]
pub(crate) struct UserRowTemplate<'a> {
    pub user: &'a UserListItem,
    pub current_user_id: &'a str,
}

pub(crate) fn render_user_row(user: &UserListItem, current_user_id: &str) -> String {
    UserRowTemplate {
        user,
        current_user_id,
    }
    .render()
    .unwrap_or_default()
}

pub async fn handler(
    RequireAdmin(user): RequireAdmin,
    State(state): State<AppState>,
    request: axum::http::Request<axum::body::Body>,
) -> impl IntoResponse {
    let users = User::list(&state.database).await.unwrap_or_default();
    let pending_count = users.iter().filter(|u| !u.is_approved()).count();
    let user_count = User::count(&state.database).await.unwrap_or(0);
    let file_count = FsNode::count_all(&state.database).await.unwrap_or(0);

    let tmpl = AdminDashboardTemplate {
        users,
        user_count,
        pending_count,
        file_count,
        current_user_id: user.id().to_string(),
    };
    let html = tmpl.render().unwrap_or_default();

    if is_htmx(&request) {
        return Html(html).into_response();
    }
    Html(wrap_bare("Admin", html)).into_response()
}
