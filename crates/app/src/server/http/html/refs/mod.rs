//! HTTP surface for inline references.
//!
//! - `GET /refs/search?kind=doc&q=…&limit=…` — JSON autocomplete for the
//!   editor's `@` trigger.
//! - `GET /refs/resolve/:entity/:id` — 302 to the resolved href, 404 if missing.
//!
//! Library lives in `crate::fs::refs`; see `docs/REFS.md` for the contract.

mod resolve;
mod search;

use axum::routing::get;
use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/search", get(search::handler))
        .route("/resolve/:entity/:id", get(resolve::handler))
}
