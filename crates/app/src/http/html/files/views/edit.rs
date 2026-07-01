use askama::Template;
use axum::extract::{Path, State};
use axum::response::{Html, IntoResponse, Redirect};
use pack_core::database::models::FsNode;
use pack_core::database::types::FsPath;

use crate::http::auth::RequireUser;
use crate::http::html::files::template::FileFormTemplate;
use crate::http::html::files::tree;
use crate::http::html::{is_htmx, wrap};
use crate::state::AppState;

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(path): Path<String>,
    request: axum::http::Request<axum::body::Body>,
) -> impl IntoResponse {
    let fs_path = match FsPath::new(&format!("/{path}")) {
        Ok(p) => p,
        Err(_) => return Redirect::to("/files").into_response(),
    };

    match FsNode::cat(&state.database, &fs_path, user.id()).await {
        Ok(node) => {
            let tmpl = FileFormTemplate {
                file_path: Some(node.path().clone()),
                content: node.content().unwrap_or_default().to_string(),
                node_id: node.id(),
                tree: tree::load(&state.database, user.id(), &[]).await,
                filter_tags: String::new(),
                chunks: None,
                versions: None,
                backlinks: None,
            };
            let html = tmpl.render().unwrap_or_default();

            if is_htmx(&request) {
                return Html(html).into_response();
            }
            Html(wrap("Edit File", html, user.is_admin())).into_response()
        }
        Err(_) => Redirect::to("/files").into_response(),
    }
}
