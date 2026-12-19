use askama::Template;
use axum::extract::State;
use axum::response::Html;

use crate::state::AppState;

#[derive(Template)]
#[template(path = "pages/login.html")]
struct LoginTemplate {
    docs_url: Option<String>,
    /// Which login providers to offer (`PACK_AUTH`).
    google: bool,
    dev_trust: bool,
}

pub async fn handler(State(state): State<AppState>) -> Html<String> {
    let tmpl = LoginTemplate {
        docs_url: state.docs_url.clone(),
        google: state.auth.google().is_some(),
        dev_trust: state.auth.dev_trust_enabled(),
    };
    Html(tmpl.render().unwrap_or_default())
}
