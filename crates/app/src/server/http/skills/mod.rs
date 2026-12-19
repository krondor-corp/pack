//! Pack's built-in skills on the Agent Skills discovery path
//! (`/.well-known/agent-skills/`), so an agent that only knows this host can
//! find and install them. Public: built-ins hold nothing user-specific. A
//! user's own skills are private and reach agents over `/mcp` instead.

mod file;
mod index;

use axum::routing::get;
use axum::Router;

use crate::state::AppState;

/// Where the router is mounted.
pub const DISCOVERY_PATH: &str = "/.well-known/agent-skills";

/// The path the discovery index gives for one skill's `SKILL.md`.
fn skill_file_path(name: &str) -> String {
    format!("{DISCOVERY_PATH}/{name}/SKILL.md")
}

// `get` answers HEAD too, which the discovery draft requires.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/index.json", get(index::handler))
        .route("/:name/SKILL.md", get(file::handler))
}
