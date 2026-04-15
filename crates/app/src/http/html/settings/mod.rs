mod views;

use axum::routing::get;
use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(views::general::handler))
        .route("/jobs", get(views::jobs::handler))
        .nest("/tags", views::tags::router())
        .nest("/api-keys", views::api_keys::router())
}
