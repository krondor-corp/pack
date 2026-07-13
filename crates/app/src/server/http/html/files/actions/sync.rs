use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use base64::Engine;
use serde::Serialize;
use uuid::Uuid;

use crate::server::http::auth::RequireUser;
use crate::state::AppState;

#[derive(Serialize)]
struct SyncResponse {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<String>,
}

/// GET /files/sync/:node_id — get full CRDT state for initial editor load
pub async fn get_state(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(node_id): Path<Uuid>,
) -> impl IntoResponse {
    match state.sync.get_state(node_id, user.id()).await {
        Ok(state_bytes) => {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&state_bytes);
            (
                StatusCode::OK,
                Json(SyncResponse {
                    ok: true,
                    state: Some(b64),
                }),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!(node_id = %node_id, error = %e, "sync get_state failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(SyncResponse {
                    ok: false,
                    state: None,
                }),
            )
                .into_response()
        }
    }
}

/// PUT /files/sync/:node_id — apply a CRDT update (binary body)
pub async fn apply_update(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(node_id): Path<Uuid>,
    body: Bytes,
) -> impl IntoResponse {
    let user_id = user.id();

    match state.sync.apply_update(node_id, user_id, &body).await {
        Ok(()) => (
            StatusCode::OK,
            Json(SyncResponse {
                ok: true,
                state: None,
            }),
        )
            .into_response(),
        Err(crate::fs::sync::SyncError::Locked(_)) => (
            StatusCode::LOCKED,
            Json(SyncResponse {
                ok: false,
                state: None,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!(node_id = %node_id, error = %e, "sync apply_update failed");
            (
                StatusCode::BAD_REQUEST,
                Json(SyncResponse {
                    ok: false,
                    state: None,
                }),
            )
                .into_response()
        }
    }
}
