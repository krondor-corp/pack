use crate::fs::FsPath;
use crate::fs::{Document, DocumentVersion};
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Redirect};
use uuid::Uuid;

use crate::server::http::auth::RequireUser;
use crate::state::AppState;

/// POST /files/versions/:version_id/restore
///
/// Restore creates a new forward version whose content equals the target.
/// History is append-only.
pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(version_id): Path<Uuid>,
) -> impl IntoResponse {
    let target = match DocumentVersion::load(&state.database, version_id).await {
        Ok(v) => v,
        Err(_) => return Redirect::to("/files").into_response(),
    };

    let node = match Document::by_id(&state.database, target.fs_node_id).await {
        Ok(n) if n.user_id() == user.id() => n,
        _ => return Redirect::to("/files").into_response(),
    };
    let path: FsPath = node.path().clone();

    // Through the live room: an open editor sees the restore, a locked
    // document refuses it before anything changes, and the save records the
    // new forward version.
    if let Err(e) = state
        .sync
        .set_text(
            target.fs_node_id,
            user.id(),
            Some(user.id()),
            &target.content_text,
        )
        .await
    {
        tracing::error!(version_id = %version_id, error = %e, "restore failed");
        return Redirect::to("/files").into_response();
    }

    Redirect::to(&format!("/files/versions{path}")).into_response()
}
