//! `GET /.well-known/agent-skills/:name/SKILL.md` — one built-in skill as
//! the file an agent installs.

use axum::extract::Path;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

use crate::skills::Skill;

pub async fn handler(Path(name): Path<String>) -> Response {
    match Skill::builtin_by_name(&name) {
        Some(skill) => (
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            skill.markdown(),
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "Not found").into_response(),
    }
}
