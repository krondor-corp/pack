//! The workspace page and the editor's live-sync endpoint.
//!
//! `/files` and every path under it serve the same shell; the workspace app
//! (`crates/app/wasm/src/workspace`) reads the URL and does the rest over
//! `/rpc`.

mod shell;
pub mod sync;

use axum::routing::get;
use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(shell::handler))
        .route("/*path", get(shell::handler))
}
