use axum::extract::{Path, State};
use axum::response::{IntoResponse, Redirect};
use pack_core::database::models::{FsNode, ResolveState, RmOptions};
use pack_core::database::types::FsPath;

use crate::http::auth::RequireUser;
use crate::state::AppState;

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(path): Path<String>,
) -> impl IntoResponse {
    let fs_path = match FsPath::new(&format!("/{path}")) {
        Ok(p) => p,
        Err(_) => return Redirect::to("/files"),
    };

    if let Ok(resolved) = FsNode::resolve(&state.database, &fs_path, user.id()).await {
        match resolved.state {
            ResolveState::Folder | ResolveState::Virtual => {
                let opts = RmOptions { recursive: true };
                let _ = FsNode::rm(&state.database, &fs_path, &opts, user.id()).await;
            }
            _ => {
                let _ = FsNode::rm(&state.database, &fs_path, &Default::default(), user.id()).await;
            }
        }
    }

    Redirect::to("/files")
}
