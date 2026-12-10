mod admin;
mod files;
mod index;
mod index_status;
mod llms_txt;
mod login;
mod palette;
mod pending_approval;
mod refs;
mod settings;
mod skill_md;
mod static_files;
mod tags;

use askama::Template;
use axum::routing::get;
use axum::Router;

use crate::state::AppState;

pub fn router(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/", get(index::handler))
        .route("/login", get(login::handler))
        .route("/llms.txt", get(llms_txt::handler))
        .route("/skill.md", get(skill_md::handler))
        .route("/pending-approval", get(pending_approval::handler))
        .route("/static/*path", get(static_files::handler))
        .nest("/files", files::router())
        .route(
            "/_sync/:node_id",
            get(files::sync::get_state).put(files::sync::apply_update),
        )
        .route("/chunks/*path", get(chunks_redirect))
        .nest("/refs", refs::router())
        .nest("/palette", palette::router())
        .nest("/settings", settings::router())
        .nest("/tags", tags::router())
        .merge(admin::router())
        .with_state(state)
}

/// GET /chunks/*path — the chunk view's old address.
async fn chunks_redirect(uri: axum::http::Uri) -> axum::response::Redirect {
    let path = uri.path().strip_prefix("/chunks").unwrap_or_default();
    axum::response::Redirect::permanent(&format!("/files{path}?view=chunks"))
}

#[derive(Template)]
#[template(path = "layouts/wrapper.html")]
struct AppLayout {
    title: String,
    content: String,
    is_admin: bool,
}

pub(crate) fn wrap(title: &str, content: String, is_admin: bool) -> String {
    let layout = AppLayout {
        title: title.to_string(),
        content,
        is_admin,
    };
    layout.render().unwrap_or_default()
}

#[derive(Template)]
#[template(path = "layouts/wrapper_bare.html")]
struct BareLayout {
    title: String,
    content: String,
}

pub(crate) fn wrap_bare(title: &str, content: String) -> String {
    let layout = BareLayout {
        title: title.to_string(),
        content,
    };
    layout.render().unwrap_or_default()
}

pub(crate) fn is_htmx(request: &axum::http::Request<axum::body::Body>) -> bool {
    is_htmx_headers(request.headers())
}

/// Header-map variant for handlers that extract `HeaderMap` instead of the
/// whole request (the settings views).
pub(crate) fn is_htmx_headers(headers: &axum::http::HeaderMap) -> bool {
    headers.contains_key("HX-Request")
}
