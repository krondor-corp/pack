mod actions;
mod filters;
mod template;
mod views;

use axum::routing::get;
use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/",
            get(views::index::handler).post(actions::create_thread::handler),
        )
        .route("/recent", get(views::recent::handler))
        .route("/:thread_id", get(views::thread::handler))
        .route(
            "/:thread_id/messages",
            get(views::thread::list_fragment).post(actions::send_message::handler),
        )
        .route("/:thread_id/stream", get(views::stream::handler))
}
