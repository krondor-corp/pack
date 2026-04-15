use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use uuid::Uuid;

use super::row_or_redirect;
use crate::database::models::User;
use crate::http::auth::RequireAdmin;
use crate::state::AppState;

pub async fn handler(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let updated = User::approve(id, &state.database).await.ok().flatten();
    if updated.is_some() {
        tracing::info!(admin = admin.email(), target = %id, "approved user");
    } else {
        tracing::warn!(target = %id, "approve: user not found");
    }
    row_or_redirect(updated, &admin.id().to_string(), &headers)
}
