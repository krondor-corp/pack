mod actions;
pub mod template;
pub mod tree;
mod views;

use axum::routing::{get, post, put};
use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(views::new::handler))
        .route(
            "/new",
            get(views::new::handler).post(actions::create::handler),
        )
        .route(
            "/edit/*path",
            get(views::edit::handler).post(actions::update::handler),
        )
        .route("/save/*path", put(actions::save::handler))
        .route(
            "/sync/:node_id",
            get(actions::sync::get_state).put(actions::sync::apply_update),
        )
        .route("/versions/*path", get(views::versions::handler))
        .route("/backlinks/*path", get(views::backlinks::handler))
        .route("/restore/:version_id", post(actions::restore::handler))
        .route("/delete/*path", post(actions::delete::handler))
        .route("/mkdir", post(actions::mkdir::handler))
        .route("/mv/*path", post(actions::mv::handler))
        .route("/*path", get(views::show::handler))
}
