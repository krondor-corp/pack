use askama::Template;
use axum::response::{Html, IntoResponse};

use crate::server::http::auth::RequireUser;
use crate::server::http::html::{is_htmx, wrap_bare};

#[derive(Template)]
#[template(path = "pages/settings/general.html")]
struct SettingsGeneralTemplate;

pub async fn handler(
    RequireUser(_user): RequireUser,
    request: axum::http::Request<axum::body::Body>,
) -> impl IntoResponse {
    let tmpl = SettingsGeneralTemplate;
    let html = tmpl.render().unwrap_or_default();

    if is_htmx(&request) {
        return Html(html).into_response();
    }
    Html(wrap_bare("Settings", html)).into_response()
}
