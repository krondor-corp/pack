use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use pack_core::database::models::FsNode;
use pack_core::database::types::FsPath;
use serde::{Deserialize, Serialize};

use crate::http::auth::RequireUser;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct MkdirBody {
    path: String,
}

#[derive(Serialize)]
pub struct MkdirResponse {
    ok: bool,
    path: Option<String>,
    error: Option<String>,
}

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Json(body): Json<MkdirBody>,
) -> impl IntoResponse {
    let fs_path = match FsPath::new(&body.path) {
        Ok(p) => p,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(MkdirResponse {
                    ok: false,
                    path: None,
                    error: Some(e),
                }),
            )
                .into_response()
        }
    };

    match FsNode::mkdir(&state.database, &fs_path, user.id()).await {
        Ok(_) => (
            StatusCode::OK,
            Json(MkdirResponse {
                ok: true,
                path: Some(fs_path.as_str().to_string()),
                error: None,
            }),
        )
            .into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(MkdirResponse {
                ok: false,
                path: None,
                error: Some(e.to_string()),
            }),
        )
            .into_response(),
    }
}
