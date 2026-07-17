//! `GET /llms.txt` — the machine-readable front door (llmstxt.org shape):
//! what this instance is, how to connect, the tool surface's sharp edges,
//! and the agent conventions. Public: it contains nothing user-specific.

use askama::Template;
use axum::extract::State;
use axum::http::header;
use axum::response::IntoResponse;

use crate::state::AppState;

#[derive(Template)]
#[template(path = "pages/llms.txt", escape = "none")]
struct LlmsTxtTemplate {
    host_name: String,
    docs_url: Option<String>,
}

pub async fn handler(State(state): State<AppState>) -> impl IntoResponse {
    let tmpl = LlmsTxtTemplate {
        host_name: state.host_name.clone(),
        docs_url: state.docs_url.clone(),
    };
    (
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        tmpl.render().unwrap_or_default(),
    )
}
