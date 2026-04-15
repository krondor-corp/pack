use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use pack_core::database::models::FsNode;
use pack_core::database::types::FsPath;
use serde::{Deserialize, Serialize};

use crate::http::auth::RequireUser;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct MvBody {
    dst: String,
}

#[derive(Serialize)]
pub struct MvResponse {
    ok: bool,
    path: Option<String>,
    error: Option<String>,
}

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(path): Path<String>,
    Json(body): Json<MvBody>,
) -> impl IntoResponse {
    let src = match FsPath::new(&format!("/{path}")) {
        Ok(p) => p,
        Err(e) => return bad_request(e),
    };

    let dst = match FsPath::new(&body.dst) {
        Ok(p) => p,
        Err(e) => return bad_request(e),
    };

    if dst == src {
        return ok_response(src.as_str().to_string());
    }

    match FsNode::mv(&state.database, &src, &dst, user.id()).await {
        Ok(node) => ok_response(node.path().as_str().to_string()),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(MvResponse {
                ok: false,
                path: None,
                error: Some(e.to_string()),
            }),
        )
            .into_response(),
    }
}

fn ok_response(path: String) -> axum::response::Response {
    (
        StatusCode::OK,
        Json(MvResponse {
            ok: true,
            path: Some(path),
            error: None,
        }),
    )
        .into_response()
}

fn bad_request(msg: String) -> axum::response::Response {
    (
        StatusCode::BAD_REQUEST,
        Json(MvResponse {
            ok: false,
            path: None,
            error: Some(msg),
        }),
    )
        .into_response()
}
