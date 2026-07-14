use crate::fs::FsPath;
use crate::fs::{FsNode, ResolveState};
use askama::Template;
use axum::extract::{Path, Query, State};
use axum::response::{Html, IntoResponse, Redirect};

use crate::server::http::auth::RequireUser;
use crate::server::http::html::files::template::{tag_csvs, FileFormTemplate};
use crate::server::http::html::files::tree::{self, parse_filter, FilterQuery};
use crate::server::http::html::{is_htmx, wrap};
use crate::state::AppState;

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
        // Folders no longer have a page: their tags live on the tree row
        // (dots + in-place popover editor). A folder URL — e.g. a breadcrumb
        // ancestor click — renders the plain files shell.
        ResolveState::Folder | ResolveState::Virtual => {
            let tags = parse_filter(&filter);
            let tmpl = FileFormTemplate {
                file_path: None,
                content: String::new(),
                node_id: uuid::Uuid::nil(),
                locked: false,
                own_tags: String::new(),
                inherited_tags: String::new(),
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
        ResolveState::Nothing => Redirect::to("/files").into_response(),
    }
}
