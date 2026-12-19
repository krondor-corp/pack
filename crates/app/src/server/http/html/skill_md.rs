//! `GET /skill.md` — the built-in `pack` skill, which teaches an agent to
//! use this pack well. The same file as
//! `/.well-known/agent-skills/pack/SKILL.md`, kept at its first address.
//! Install: `curl -fsSL <host>/skill.md -o ~/.claude/skills/pack/SKILL.md`.

use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

use crate::skills::Skill;

pub async fn handler() -> Response {
    match Skill::builtin_by_name("pack") {
        Some(skill) => (
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            skill.markdown(),
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "Not found").into_response(),
    }
}
