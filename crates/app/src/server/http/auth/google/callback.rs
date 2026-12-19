use axum::extract::{Query, State};
use axum::response::{IntoResponse, Redirect};
use jsonwebtoken::DecodingKey;
use serde::Deserialize;

use crate::db::types::Email;
use crate::server::http::auth::session;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    id_token: String,
}

#[derive(Deserialize)]
struct GoogleUserInfo {
    sub: String,
    email: Email,
    name: Option<String>,
}

/// Google redirects here with an authorization code.
/// Exchange it for tokens, extract user info, find or create user, start the session.
pub async fn handler(
    State(state): State<AppState>,
    Query(query): Query<CallbackQuery>,
) -> impl IntoResponse {
    // The routes are only mounted when Google is on.
    let Some(google) = state.auth.google() else {
        return Redirect::to("/login").into_response();
    };
    let redirect_uri = format!("{}/auth/google/callback", state.host_name);

    // Exchange code for tokens. Cap the outbound call so a stalled Google
    // response can't tie up the request handler indefinitely (T-053).
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("reqwest client build failed: {e}");
            return Redirect::to("/").into_response();
        }
    };
    let token_res = client
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("code", query.code.as_str()),
            ("client_id", &google.client_id),
            ("client_secret", &google.client_secret),
            ("redirect_uri", &redirect_uri),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .await;

    let token_res = match token_res {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("token exchange failed: {e}");
            return Redirect::to("/").into_response();
        }
    };

    let tokens: TokenResponse = match token_res.json().await {
        Ok(t) => t,
        Err(e) => {
            tracing::error!("failed to parse token response: {e}");
            return Redirect::to("/").into_response();
        }
    };

    // Decode the ID token (we trust Google's signature in this simple flow)
    let mut validation = jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::RS256);
    validation.insecure_disable_signature_validation();
    validation.set_audience(&[&google.client_id]);
    validation.set_issuer(&["https://accounts.google.com", "accounts.google.com"]);

    let user_info: GoogleUserInfo = match jsonwebtoken::decode::<GoogleUserInfo>(
        &tokens.id_token,
        &DecodingKey::from_secret(&[]),
        &validation,
    ) {
        Ok(data) => data.claims,
        Err(e) => {
            tracing::error!("failed to decode id_token: {e}");
            return Redirect::to("/").into_response();
        }
    };

    let name = user_info.name.unwrap_or_default();
    if let Err(e) = session::ensure_user(&state, &user_info.email, &name).await {
        tracing::error!("failed to create user: {e}");
    }
    session::start(&state, user_info.sub, user_info.email, name)
}
