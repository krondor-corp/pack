use askama::Template;
use axum::extract::{Path, State};
use axum::response::{Html, IntoResponse, Redirect};
use chrono::{DateTime, Utc};

use pack_core::database::models::{FsNode, ResolveState};
use pack_core::database::types::FsPath;

use crate::http::auth::RequireUser;
use crate::http::html::files::template::{ChunkView, ChunksPanel, FileFormTemplate};
use crate::http::html::files::tree;
use crate::http::html::{is_htmx, wrap};
use crate::state::AppState;

const CHUNK_ESTIMATE_WORD_RATIO: f32 = 1.3;

#[derive(sqlx::FromRow)]
struct ChunkRow {
    position: i32,
    heading_path: Vec<String>,
    content: String,
    archived_at: Option<DateTime<Utc>>,
}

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

    let rows: Vec<ChunkRow> = sqlx::query_as(
        "SELECT position, heading_path, content, archived_at \
         FROM document_chunk \
         WHERE fs_node_id = $1 \
         ORDER BY archived_at NULLS FIRST, position",
    )
    .bind(node.id())
    .fetch_all(&*state.database)
    .await
    .unwrap_or_default();

    let (live, archived): (Vec<ChunkView>, Vec<ChunkView>) = rows
        .into_iter()
        .map(chunk_view_from)
        .partition(|c| c.archived_at.is_none());

    let tmpl = FileFormTemplate {
        file_path: Some(node.path().clone()),
        content: node.content().unwrap_or_default().to_string(),
        node_id: node.id(),
        tree: tree::load(&state.database, user.id(), &[]).await,
        filter_tags: String::new(),
        chunks: Some(ChunksPanel { live, archived }),
        versions: None,
        backlinks: None,
    };
    let html = tmpl.render().unwrap_or_default();

    if is_htmx(&request) {
        return Html(html).into_response();
    }
    Html(wrap("Chunks", html, user.is_admin())).into_response()
}

fn chunk_view_from(r: ChunkRow) -> ChunkView {
    let words = r.content.split_whitespace().count();
    let token_estimate = (words as f32 * CHUNK_ESTIMATE_WORD_RATIO).ceil() as usize;
    let heading_path = if r.heading_path.is_empty() {
        String::from("(root)")
    } else {
        r.heading_path.join(" › ")
    };
    ChunkView {
        position: r.position,
        heading_path,
        content: r.content,
        token_estimate,
        archived_at: r
            .archived_at
            .map(|t| t.format("%Y-%m-%d %H:%M UTC").to_string()),
    }
}
