//! Tag-UI endpoints that are not part of the `/settings/tags` CRUD page.
//! Tag reads/writes go through the `/rpc` procedures (`get_tags`/`update_document`)
//! used by the WASM islands — only the browse page lives here.

mod browse;

use axum::routing::get;
use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/browse", get(browse::handler))
}
