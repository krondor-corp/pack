use askama::Template;
use axum::response::{Html, IntoResponse};

use crate::server::http::auth::RequireUser;
use crate::server::http::html::wrap;

#[derive(Template)]
#[template(path = "pages/files/workspace.html")]
struct WorkspaceTemplate;

/// GET /files, /files/*path — the workspace shell. The path is the app's to
/// read: a document that does not exist is reported in the page.
pub async fn handler(RequireUser(user): RequireUser) -> impl IntoResponse {
    let html = WorkspaceTemplate.render().unwrap_or_default();
    Html(wrap("Files", html, user.is_admin()))
}
