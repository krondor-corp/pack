//! `GET /skill.md` — a pullable Agent Skills file (SKILL.md) teaching an
//! agent to use this pack well. Install:
//! `curl -fsSL <host>/skill.md -o ~/.claude/skills/pack/SKILL.md`.
//! Versioned with the product so the doctrine can't drift from the tools.

use askama::Template;
use axum::extract::State;
use axum::http::header;
use axum::response::IntoResponse;

use crate::state::AppState;

#[derive(Template)]
#[template(path = "pages/skill.md", escape = "none")]
struct SkillMdTemplate {
    host_name: String,
}

pub async fn handler(State(state): State<AppState>) -> impl IntoResponse {
    let tmpl = SkillMdTemplate {
        host_name: state.host_name.clone(),
    };
    (
        [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
        tmpl.render().unwrap_or_default(),
    )
}
