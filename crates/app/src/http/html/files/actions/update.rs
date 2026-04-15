use axum::extract::{Path, State};
use axum::response::{IntoResponse, Redirect};
use axum::Form;
use pack_core::database::models::FsNode;
use pack_core::database::types::FsPath;
use serde::Deserialize;

use crate::http::auth::RequireUser;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct FileForm {
    content: String,
}

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(path): Path<String>,
    Form(form): Form<FileForm>,
) -> impl IntoResponse {
    let fs_path = match FsPath::new(&format!("/{path}")) {
        Ok(p) => p,
        Err(_) => return Redirect::to("/files"),
    };

    let content = if form.content.is_empty() {
        None
    } else {
        Some(form.content.as_str())
    };
    let _ = FsNode::write(&state.database, &fs_path, content, user.id()).await;
    Redirect::to(&format!("/files/{path}"))
}
