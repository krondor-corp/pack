use crate::fs::FsPath;
use crate::fs::{FsNode, ResolveState};
use askama::Template;
use axum::extract::{Path, State};
use axum::response::{Html, IntoResponse, Redirect};

use crate::server::http::auth::RequireUser;
use crate::server::http::html::files::template::{
    tag_csvs, BacklinkView, BacklinksPanel, FileFormTemplate,
};
use crate::server::http::html::files::tree;
use crate::server::http::html::{is_htmx, wrap};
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

    let resolved = match FsNode::resolve(&state.database, &fs_path, user.id()).await {
        Ok(r) => r,
        Err(_) => return Redirect::to("/files").into_response(),
    };

    let node = match resolved.state {
        ResolveState::Document => resolved.node.unwrap(),
        _ => return Redirect::to("/files").into_response(),
    };

    let entries: Vec<BacklinkView> = FsNode::backlinks_to(&state.database, node.id(), user.id())
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|n| BacklinkView {
            name: n.path().name().to_string(),
            path: n.path().to_string(),
        })
        .collect();

    let tmpl = FileFormTemplate {
        file_path: Some(node.path().clone()),
        content: node.content().unwrap_or_default().to_string(),
        node_id: node.id(),
        locked: node.is_locked(),
        own_tags: tag_csvs(node.tags(), node.effective_tags()).0,
        inherited_tags: tag_csvs(node.tags(), node.effective_tags()).1,
        tree: tree::load(&state.database, &state.ai, user.id(), &[], "").await,
        filter_tags: String::new(),
        filter_chips: Vec::new(),
        filter_q: String::new(),
        filter_qs: String::new(),
        chunks: None,
        versions: None,
        backlinks: Some(BacklinksPanel { entries }),
    };
    let html = tmpl.render().unwrap_or_default();

    if is_htmx(&request) {
        return Html(html).into_response();
    }
    Html(wrap("Backlinks", html, user.is_admin())).into_response()
}
