use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect};
use uuid::Uuid;

use super::row_or_redirect;
use crate::database::models::{User, UserPatch};
use crate::http::auth::RequireAdmin;
use crate::state::AppState;

pub async fn handler(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if admin.id() == id {
        return Redirect::to("/_admin/").into_response();
    }
    let updated = match User::find_by_id(id, &state.database).await.ok().flatten() {
        Some(user) => {
            let patch = UserPatch {
                is_admin: Some(false),
                ..Default::default()
            };
            user.patch(patch, &state.database).await.ok()
        }
        None => None,
    };
    if updated.is_some() {
        tracing::info!(admin = admin.email(), target = %id, "demoted user from admin");
    }
    row_or_redirect(updated, &admin.id().to_string(), &headers)
}
