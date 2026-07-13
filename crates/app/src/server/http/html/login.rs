use askama::Template;
use axum::extract::State;
use axum::response::Html;

use crate::state::AppState;

#[derive(Template)]
#[template(path = "pages/login.html")]
struct LoginTemplate {
    docs_url: Option<String>,
}

pub async fn handler(State(state): State<AppState>) -> Html<String> {
    let tmpl = LoginTemplate {
        docs_url: state.docs_url.clone(),
    };
    Html(tmpl.render().unwrap_or_default())
}
