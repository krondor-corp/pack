use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Form;
use serde::Deserialize;

use crate::auth::{User, UserPatch};
use crate::db::types::Email;
use crate::server::http::auth::session;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct Submit {
    email: String,
}

/// `POST /auth/dev/login` — sign in as the typed email. Everyone who signs
/// in this way is an approved admin: there is nobody to approve them.
pub async fn handler(State(state): State<AppState>, Form(form): Form<Submit>) -> Response {
    let Ok(email) = Email::parse(&form.email) else {
        return (StatusCode::BAD_REQUEST, "that is not an email address").into_response();
    };
    let name = form
        .email
        .trim()
        .split('@')
        .next()
        .unwrap_or("dev")
        .to_string();

    match trusted_user(&state, &email, &name).await {
        Ok(user) => session::start(
            &state,
            format!("dev:{email}"),
            email,
            user.name().to_string(),
        ),
        Err(e) => {
            tracing::error!("dev sign-in failed: {e}");
            (StatusCode::INTERNAL_SERVER_ERROR, "could not sign in").into_response()
        }
    }
}

/// The user for `email`, created if new, and made an approved admin.
async fn trusted_user(state: &AppState, email: &Email, name: &str) -> Result<User, sqlx::Error> {
    let mut user = session::ensure_user(state, email, name).await?;
    if !user.is_admin() {
        let patch = UserPatch {
            name: None,
            is_admin: Some(true),
        };
        user = user.patch(patch, &state.database).await?;
    }
    if !user.is_approved() {
        if let Some(approved) = User::approve(user.id(), &state.database).await? {
            user = approved;
        }
    }
    Ok(user)
}
