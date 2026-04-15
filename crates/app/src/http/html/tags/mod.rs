//! Tag-UI endpoints that are not part of the `/settings/tags` CRUD page:
//!
//! - `GET /tags/search?q=…` — autocomplete for the chip input
//! - `GET /tags/for/:node_id` — current tags on a document (JSON)
//! - `POST /tags/for/:node_id` — replace the tag set on a document (form)

mod apply;
mod browse;
mod search;

use axum::routing::get;
use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/search", get(search::handler))
        .route("/browse", get(browse::handler))
        .route("/for/:node_id", get(apply::get_for).post(apply::apply))
}
