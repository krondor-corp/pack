//! The auth HTTP boundary: session/bearer extractors, the login providers
//! (Google OAuth; with the `dev-login` feature, the [`dev`] trust-mode
//! form), the device-code flow, and logout. Which providers are on comes
//! from `PACK_AUTH` (`config::AuthConfig`); each mounts its own routes, and
//! all of them start a session through [`session`]. Models live in
//! `crate::auth`.

#[cfg(feature = "dev-login")]
mod dev;
pub mod device;
mod google;
mod logout;
mod session;

use axum::async_trait;
use axum::extract::{FromRequestParts, OriginalUri};
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect};
use axum::routing::get;
use axum::Router;
use jsonwebtoken::{decode, DecodingKey, Validation};
use serde::{Deserialize, Serialize};

use crate::auth::{ApiKey, User};
use crate::config::AuthProvider;
use crate::db::types::Email;
use crate::db::Database;
use crate::state::AppState;

pub fn router(state: &AppState) -> Router<AppState> {
    let mut router = Router::new()
        .nest("/device", device::router())
        .route("/logout", get(logout::handler));
    // Each enabled provider mounts its own routes; a disabled one is a 404.
    for provider in state.auth.providers() {
        router = match provider {
            AuthProvider::Google(_) => router.nest("/google", google::router()),
            #[cfg(feature = "dev-login")]
            AuthProvider::DevTrust => router.nest("/dev", dev::router()),
        };
    }
    router
}

/// JWT claims stored in the session cookie.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub email: Email,
    pub name: String,
    pub exp: usize,
}

/// Extractor: optional logged-in user from DB.
pub struct OptionalUser(pub Option<User>);

/// Extractor: requires a logged-in user. Redirects to login if missing.
pub struct RequireUser(pub User);

/// Extractor: requires a logged-in admin user. Returns 403 if not admin.
pub struct RequireAdmin(pub User);

/// Extractor: the authenticated principal plus the API key it used, if any.
/// `api_key` is `Some` only on the bearer-token path (session cookies → `None`).
/// Same approval gate as [`RequireUser`]. Used by the `/mcp` and `/rpc`
/// transports so procedures can see the key (e.g. for tag write-stamping).
pub struct Caller {
    pub user: User,
    pub api_key: Option<ApiKey>,
}

#[async_trait]
impl FromRequestParts<crate::state::AppState> for Caller {
    type Rejection = axum::response::Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &crate::state::AppState,
    ) -> Result<Self, Self::Rejection> {
        match resolve_principal(parts, &state.database, &state.service_secret).await {
            Some((user, api_key)) if user.is_approved() || user.is_admin() => {
                Ok(Caller { user, api_key })
            }
            Some(_) => Err(pending_approval_response(parts)),
            None => Err(unauthorized_response(parts, state)),
        }
    }
}

#[async_trait]
impl FromRequestParts<crate::state::AppState> for OptionalUser {
    type Rejection = StatusCode;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &crate::state::AppState,
    ) -> Result<Self, Self::Rejection> {
        let user = resolve_user(parts, &state.database, &state.service_secret).await;
        Ok(OptionalUser(user))
    }
}

#[async_trait]
impl FromRequestParts<crate::state::AppState> for RequireUser {
    type Rejection = axum::response::Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &crate::state::AppState,
    ) -> Result<Self, Self::Rejection> {
        match resolve_user(parts, &state.database, &state.service_secret).await {
            Some(user) if user.is_approved() || user.is_admin() => Ok(RequireUser(user)),
            Some(_) => Err(pending_approval_response(parts)),
            None => Err(unauthorized_response(parts, state)),
        }
    }
}

#[async_trait]
impl FromRequestParts<crate::state::AppState> for RequireAdmin {
    type Rejection = axum::response::Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &crate::state::AppState,
    ) -> Result<Self, Self::Rejection> {
        match resolve_user(parts, &state.database, &state.service_secret).await {
            Some(user) if user.is_admin() => Ok(RequireAdmin(user)),
            Some(_) => Err(StatusCode::FORBIDDEN.into_response()),
            None => Err(unauthorized_response(parts, state)),
        }
    }
}

/// True when the request targets a programmatic API surface (`/mcp` or
/// `/rpc`) whose callers — agents, the CLI, the WASM islands' fetch — need
/// status codes, not browser redirects. We read `OriginalUri` because axum's
/// `nest(...)` strips the prefix from `parts.uri` before the extractor runs,
/// so `parts.uri.path()` is `/` inside the handler — always falling through
/// to the browser branch.
fn is_api_request(parts: &Parts) -> bool {
    let path = parts
        .extensions
        .get::<OriginalUri>()
        .map(|u| u.0.path())
        .unwrap_or_else(|| parts.uri.path());
    path.starts_with("/mcp") || path.starts_with("/rpc")
}

/// API clients hitting `/mcp` or `/rpc` get a 401 + WWW-Authenticate. Browser
/// flows on every other route get the redirect (preserving session-based UX).
fn unauthorized_response(parts: &Parts, state: &AppState) -> axum::response::Response {
    if is_api_request(parts) {
        (
            StatusCode::UNAUTHORIZED,
            [("WWW-Authenticate", r#"Bearer realm="pack""#)],
        )
            .into_response()
    } else {
        Redirect::to(state.auth.login_path()).into_response()
    }
}

/// Signed-in but not yet approved. API surfaces see a 403 with a JSON error
/// body so agents can surface it; everything else redirects to the public
/// `/pending-approval` page.
fn pending_approval_response(parts: &Parts) -> axum::response::Response {
    if is_api_request(parts) {
        (
            StatusCode::FORBIDDEN,
            [("content-type", "application/json")],
            r#"{"error":"account_pending_approval","contact":"al@krondor.org"}"#,
        )
            .into_response()
    } else {
        Redirect::to("/pending-approval").into_response()
    }
}

/// Decode the session JWT or fall back to an `Authorization: Bearer <api_key>`
/// header, then look up the user in the database. Also returns the matched
/// `ApiKey` on the bearer path (session-cookie callers get `None`).
async fn resolve_principal(
    parts: &Parts,
    db: &Database,
    secret: &str,
) -> Option<(User, Option<ApiKey>)> {
    if let Some(claims) = extract_claims(parts, secret) {
        let user = User::find_by_email(&claims.email, db).await.ok().flatten();
        if user.is_none() {
            tracing::warn!(
                email = %claims.email,
                "session valid but user not found in DB"
            );
        }
        return user.map(|u| (u, None));
    }

    if let Some(token) = extract_bearer(parts) {
        return ApiKey::verify(db, &token)
            .await
            .ok()
            .flatten()
            .map(|(user, key)| (user, Some(key)));
    }

    tracing::debug!("no session cookie and no bearer token");
    None
}

/// User-only resolution, for extractors that don't need the API key.
async fn resolve_user(parts: &Parts, db: &Database, secret: &str) -> Option<User> {
    resolve_principal(parts, db, secret)
        .await
        .map(|(user, _)| user)
}

fn extract_bearer(parts: &Parts) -> Option<String> {
    let header = parts.headers.get("authorization")?.to_str().ok()?;
    let token = header
        .strip_prefix("Bearer ")
        .or_else(|| header.strip_prefix("bearer "))?;
    let trimmed = token.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn extract_claims(parts: &Parts, secret: &str) -> Option<Claims> {
    let cookie_header = parts.headers.get("cookie")?.to_str().ok()?;

    let session_value = cookie_header
        .split(';')
        .filter_map(|c| {
            let mut parts = c.trim().splitn(2, '=');
            let name = parts.next()?.trim();
            let value = parts.next()?.trim();
            if name == "session" {
                Some(value.to_string())
            } else {
                None
            }
        })
        .next()?;

    if secret.is_empty() {
        return None;
    }

    let token_data = decode::<Claims>(
        &session_value,
        &DecodingKey::from_secret(secret.as_bytes()),
        &Validation::new(jsonwebtoken::Algorithm::HS256),
    )
    .ok()?;

    Some(token_data.claims)
}
