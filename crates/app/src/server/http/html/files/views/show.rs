use crate::fs::FsPath;
use crate::fs::{FsNode, ResolveState};
use askama::Template;
use axum::extract::{Path, Query, State};
use axum::response::{Html, IntoResponse, Redirect};

use crate::server::http::auth::RequireUser;
use crate::server::http::html::files::template::{tag_csvs, FileFormTemplate};
use crate::server::http::html::files::tree::{self, parse_filter, FilterQuery, TreeEntry};
use crate::server::http::html::{is_htmx, wrap};
use crate::state::AppState;

/// Folder view: the same editor-layout shell (tree kept), with the folder's
/// tag editor (WASM island) in the editor space. Rendered when a folder path
/// is opened; documents still open in the document editor.
#[derive(Template)]
#[template(path = "pages/files/folder.html")]
struct FolderViewTemplate {
    path: String,
    tree: Vec<TreeEntry>,
    /// Active tree filter (comma-separated) — the shared tree_pane partial
    /// needs it, and folder navigation must not drop the filter.
    filter_tags: String,
    /// Always `None` here; the shared partial highlights the active document.
    file_path: Option<FsPath>,
    /// Active free-text filter (the palette's committed search).
    filter_q: String,
    /// Prebuilt `?tags=…&q=…` suffix tree links carry.
    filter_qs: String,
    /// Filter tags resolved to chips (name + registry color).
    filter_chips: Vec<tree::FilterChip>,
    /// The folder's immediate children, for the contents listing.
    children: Vec<tree::TreeEntry>,
    /// The folder's own tags (CSV) — feeds the tag-editor skeleton/island.
    own_tags: String,
    /// Tags inherited from ancestor folders (CSV). Empty for virtual folders.
    inherited_tags: String,
}

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(path): Path<String>,
    Query(filter): Query<FilterQuery>,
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

    match resolved.state {
        ResolveState::Document => {
            let node = resolved.node.unwrap();
            let tags = parse_filter(&filter);
            let tmpl = FileFormTemplate {
                file_path: Some(node.path().clone()),
                content: node.content().unwrap_or_default().to_string(),
                node_id: node.id(),
                locked: node.is_locked(),
                own_tags: tag_csvs(node.tags(), node.effective_tags()).0,
                inherited_tags: tag_csvs(node.tags(), node.effective_tags()).1,
                tree: tree::load(&state.database, &state.ai, user.id(), &tags, filter.q()).await,
                filter_q: filter.q().to_string(),
                filter_qs: tree::filter_query_string(
                    filter.tags.as_deref().unwrap_or(""),
                    filter.q(),
                ),
                filter_chips: tree::filter_chips(&state.database, user.id(), &tags).await,
                filter_tags: filter.tags.unwrap_or_default(),
                chunks: None,
                versions: None,
                backlinks: None,
            };
            let html = tmpl.render().unwrap_or_default();
            if is_htmx(&request) {
                Html(html).into_response()
            } else {
                Html(wrap("Files", html, user.is_admin())).into_response()
            }
        }
        // A folder (real or virtual) opens the folder view — the shared tree
        // (filter preserved) plus the folder's tag editor island.
        ResolveState::Folder | ResolveState::Virtual => {
            let tags = parse_filter(&filter);
            // Virtual folders have no node row, hence no tags to pre-render.
            let (own_tags, inherited_tags) = resolved
                .node
                .as_ref()
                .map(|n| tag_csvs(n.tags(), n.effective_tags()))
                .unwrap_or_default();
            let loaded = tree::load(&state.database, &state.ai, user.id(), &tags, filter.q()).await;
            let children: Vec<tree::TreeEntry> = loaded
                .iter()
                .filter(|e| {
                    e.path
                        .as_str()
                        .strip_prefix(&format!("{}/", fs_path.as_str()))
                        .is_some_and(|rest| !rest.contains('/'))
                })
                .map(|e| tree::TreeEntry {
                    path: e.path.clone(),
                    name: e.name.clone(),
                    depth: e.depth,
                    is_folder: e.is_folder,
                })
                .collect();
            let tmpl = FolderViewTemplate {
                path: fs_path.as_str().to_string(),
                tree: loaded,
                children,
                filter_q: filter.q().to_string(),
                filter_qs: tree::filter_query_string(
                    filter.tags.as_deref().unwrap_or(""),
                    filter.q(),
                ),
                filter_chips: tree::filter_chips(&state.database, user.id(), &tags).await,
                filter_tags: filter.tags.unwrap_or_default(),
                file_path: None,
                own_tags,
                inherited_tags,
            };
            let html = tmpl.render().unwrap_or_default();
            if is_htmx(&request) {
                Html(html).into_response()
            } else {
                Html(wrap("Folder", html, user.is_admin())).into_response()
            }
        }
        ResolveState::Nothing => Redirect::to("/files").into_response(),
    }
}
