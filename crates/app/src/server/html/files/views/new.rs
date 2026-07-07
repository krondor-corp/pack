use askama::Template;
use axum::extract::{Query, State};
use axum::response::{Html, IntoResponse};
use uuid::Uuid;

use crate::server::auth::RequireUser;
use crate::server::html::files::template::FileFormTemplate;
use crate::server::html::files::tree::{self, parse_filter, FilterQuery};
use crate::server::html::{is_htmx, wrap};
use crate::state::AppState;

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Query(filter): Query<FilterQuery>,
    request: axum::http::Request<axum::body::Body>,
) -> impl IntoResponse {
    let tags = parse_filter(&filter);
    let tmpl = FileFormTemplate {
        file_path: None,
        content: String::new(),
        node_id: Uuid::nil(),
        tree: tree::load(&state.database, user.id(), &tags).await,
        filter_tags: filter.tags.unwrap_or_default(),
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
