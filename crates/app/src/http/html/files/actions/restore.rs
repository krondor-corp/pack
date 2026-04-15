use axum::extract::{Path, State};
use axum::response::{IntoResponse, Redirect};
use pack_core::database::models::{DocumentVersion, FsNode};
use pack_core::database::types::FsPath;
use uuid::Uuid;

use crate::http::auth::RequireUser;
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

    let node = match FsNode::cat_by_id(&state.database, target.fs_node_id).await {
        Ok(n) if n.user_id() == user.id() => n,
        _ => return Redirect::to("/files").into_response(),
    };
    let path: FsPath = node.path().clone();

    let update_bytes = state
        .sync
        .swap_text(target.fs_node_id, &target.content_text);

    if let Err(e) = DocumentVersion::create(
        &state.database,
        target.fs_node_id,
        update_bytes,
        target.content_text.clone(),
        Some(user.id()),
    )
    .await
    {
        tracing::error!(
            version_id = %version_id,
            error = %e,
            "failed to record restore as new version"
        );
    }

    let content_opt = if target.content_text.is_empty() {
        None
    } else {
        Some(target.content_text.as_str())
    };
    if let Err(e) = FsNode::write(&state.database, &path, content_opt, user.id()).await {
        tracing::error!(path = %path, error = %e, "failed to write fs_node on restore");
        return Redirect::to("/files").into_response();
    }

    state.tasks.enqueue_chunk_embed(target.fs_node_id);

    Redirect::to(&format!("/files/versions{path}")).into_response()
}
