use crate::auth::User;
use crate::fs::FsPath;
use crate::fs::{DocumentVersion, FsNode, ResolveState};
use askama::Template;
use axum::extract::{Path, State};
use axum::response::{Html, IntoResponse, Redirect};
use std::collections::HashMap;
use uuid::Uuid;

use crate::server::http::auth::RequireUser;
use crate::server::http::html::files::template::{
    tag_csvs, FileFormTemplate, VersionView, VersionsPanel,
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

    let mut rows: Vec<DocumentVersion> = DocumentVersion::list(&state.database, node.id())
        .await
        .unwrap_or_default();

    let author_ids: Vec<Uuid> = rows.iter().filter_map(|r| r.author_id).collect();
    let authors = load_authors(&state, &author_ids).await;

    rows.sort_by_key(|b| std::cmp::Reverse(b.seq));
    let mut entries: Vec<VersionView> = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        let lines = row.content_text.lines().count();
        let prior_lines = rows.get(i + 1).map(|r| r.content_text.lines().count());
        let line_delta = match prior_lines {
            Some(p) => lines as i32 - p as i32,
            None => lines as i32,
        };
        let author = row
            .author_id
            .and_then(|id| authors.get(&id).cloned())
            .unwrap_or_else(|| "—".to_string());
        entries.push(VersionView {
            id: row.id,
            seq: row.seq,
            author,
            created_at: row.created_at.format("%Y-%m-%d %H:%M UTC").to_string(),
            line_delta,
            line_count: lines,
        });
    }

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
        versions: Some(VersionsPanel { entries }),
        backlinks: None,
    };
    let html = tmpl.render().unwrap_or_default();

    if is_htmx(&request) {
        return Html(html).into_response();
    }
    Html(wrap("History", html, user.is_admin())).into_response()
}

async fn load_authors(state: &AppState, ids: &[Uuid]) -> HashMap<Uuid, String> {
    let mut out = HashMap::new();
    if ids.is_empty() {
        return out;
    }
    let users = User::list(&state.database).await.unwrap_or_default();
    for u in users {
        if ids.contains(&u.id()) {
            out.insert(u.id(), u.name().to_string());
        }
    }
    out
}
