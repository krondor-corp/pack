use axum::extract::State;
use axum::response::{IntoResponse, Redirect};

use crate::chat::ChatThreadManager;
use crate::http::auth::RequireUser;
use crate::state::AppState;

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let manager = ChatThreadManager::new(state.database.clone());
    match manager.create_thread(user.id()).await {
        Ok(thread) => Redirect::to(&format!("/chat/{}", thread.id())),
        Err(e) => {
            tracing::error!(error = %e, "create_thread failed");
            Redirect::to("/chat")
        }
    }
}
