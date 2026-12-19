//! Starting a session: the part of signing in every login provider shares.
//! A provider asserts an email its own way, then makes sure the user exists
//! and sets the session cookie through here.

use axum::response::{IntoResponse, Redirect, Response};
use jsonwebtoken::{encode, EncodingKey, Header};

use crate::auth::User;
use crate::db::types::Email;
use crate::server::http::auth::Claims;
use crate::state::AppState;

/// How long a session lasts.
const SESSION_HOURS: i64 = 24;

/// The user with this email, created if this is their first sign-in.
pub(super) async fn ensure_user(
    state: &AppState,
    email: &Email,
    name: &str,
) -> Result<User, sqlx::Error> {
    match User::find_by_email(email, &state.database).await? {
        Some(user) => Ok(user),
        None => User::create(email, name, &state.database).await,
    }
}

/// Set the session cookie for `email` and send the browser to the app.
/// `sub` is the provider's own id for the account.
pub(super) fn start(state: &AppState, sub: String, email: Email, name: String) -> Response {
    let exp = chrono::Utc::now() + chrono::Duration::hours(SESSION_HOURS);
    let claims = Claims {
        sub,
        email,
        name,
        exp: exp.timestamp() as usize,
    };

    let token = match encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(state.service_secret.as_bytes()),
    ) {
        Ok(t) => t,
        Err(e) => {
            tracing::error!("failed to create session token: {e}");
            return Redirect::to("/").into_response();
        }
    };

    let max_age = SESSION_HOURS * 3600;
    let cookie = format!("session={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}");
    (
        [(axum::http::header::SET_COOKIE, cookie)],
        Redirect::to("/files"),
    )
        .into_response()
}
