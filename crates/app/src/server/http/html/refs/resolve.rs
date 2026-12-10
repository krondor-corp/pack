use crate::fs::refs::{Ref, RefEntity, RefStatus};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect};
use uuid::Uuid;

use crate::server::http::auth::RequireUser;
use crate::state::AppState;

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path((entity, id)): Path<(String, Uuid)>,
) -> impl IntoResponse {
    let entity = RefEntity::parse(&entity);
    let r = Ref::new(entity, id);
    let resolved = state
        .refs
        .resolve(std::slice::from_ref(&r), user.id())
        .await;

    match resolved.get(&r) {
        Some(rr) if rr.status == RefStatus::Ok => Redirect::to(&rr.href).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}
