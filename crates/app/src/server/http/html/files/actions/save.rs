use crate::fs::FsPath;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::server::http::auth::RequireUser;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct SaveBody {
    content: String,
}

#[derive(Serialize)]
pub struct SaveResponse {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    node_id: Option<Uuid>,
}

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(path): Path<String>,
    Json(body): Json<SaveBody>,
) -> impl IntoResponse {
    let fs_path = match FsPath::new(&format!("/{path}")) {
        Ok(p) => p,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(SaveResponse {
                    ok: false,
                    node_id: None,
                }),
            )
                .into_response()
        }
    };

    match state
        .sync
        .write(&fs_path, &body.content, user.id(), Some(user.id()))
        .await
    {
        Ok(node_id) => (
            StatusCode::OK,
            Json(SaveResponse {
                ok: true,
                node_id: Some(node_id),
            }),
        )
            .into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(SaveResponse {
                ok: false,
                node_id: None,
            }),
        )
            .into_response(),
    }
}
