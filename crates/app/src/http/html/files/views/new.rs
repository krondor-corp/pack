use askama::Template;
use axum::extract::State;
use axum::response::{Html, IntoResponse};
use uuid::Uuid;

use crate::http::auth::RequireUser;
use crate::http::html::files::template::FileFormTemplate;
use crate::http::html::files::tree;
use crate::http::html::{is_htmx, wrap};
use crate::state::AppState;

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    request: axum::http::Request<axum::body::Body>,
) -> impl IntoResponse {
    let tmpl = FileFormTemplate {
        file_path: None,
        content: String::new(),
        node_id: Uuid::nil(),
        tree: tree::load(&state.database, user.id()).await,
        chunks: None,
        versions: None,
        backlinks: None,
    };
    let html = tmpl.render().unwrap_or_default();

    if is_htmx(&request) {
        return Html(html).into_response();
    }
    Html(wrap("New File", html, user.is_admin())).into_response()
}
