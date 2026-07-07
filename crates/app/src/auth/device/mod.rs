//! OAuth 2.0 device-authorization flow (RFC 8628) for the `pack` CLI.
//!
//! 1. CLI `POST /auth/device/code` → `{device_code, user_code, verification_uri…}`.
//! 2. User opens `verification_uri_complete` in a browser (reusing their Google
//!    session) and approves → server mints an API key and attaches it.
//! 3. CLI polls `POST /auth/device/token` with the device_code → gets the key.

mod store;

pub use store::DeviceStore;

use askama::Template;
use axum::extract::{Form, Query, State};
use axum::response::Html;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use super::RequireUser;
use crate::auth::ApiKey;
use crate::state::AppState;
use store::{PollResult, POLL_INTERVAL_SECS, TTL_SECS};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/code", post(request_code))
        .route("/", get(approve_page))
        .route("/approve", post(approve_submit))
        .route("/token", post(poll_token))
}

/// `POST /auth/device/code` — start a device grant. Unauthenticated.
async fn request_code(State(state): State<AppState>) -> Json<Value> {
    let (device_code, user_code) = state.device.create();
    let base = state.host_name.trim_end_matches('/');
    Json(json!({
        "device_code": device_code,
        "user_code": user_code,
        "verification_uri": format!("{base}/auth/device"),
        "verification_uri_complete": format!("{base}/auth/device?code={user_code}"),
        "expires_in": TTL_SECS,
        "interval": POLL_INTERVAL_SECS,
    }))
}

#[derive(Deserialize)]
struct CodeQuery {
    code: Option<String>,
}

#[derive(Template)]
#[template(path = "pages/auth/device_approve.html")]
struct DeviceApproveTemplate {
    code: String,
}

#[derive(Template)]
#[template(path = "pages/auth/device_result.html")]
struct DeviceResultTemplate {
    title: String,
    message: String,
}

fn result_page(title: &str, message: &str) -> Html<String> {
    let tmpl = DeviceResultTemplate {
        title: title.to_string(),
        message: message.to_string(),
    };
    Html(tmpl.render().unwrap_or_default())
}

/// `GET /auth/device?code=…` — the browser approval page. Requires a logged-in
/// session (redirects to Google login if missing).
async fn approve_page(RequireUser(_user): RequireUser, Query(q): Query<CodeQuery>) -> Html<String> {
    let tmpl = DeviceApproveTemplate {
        code: q.code.unwrap_or_default(),
    };
    Html(tmpl.render().unwrap_or_default())
}

#[derive(Deserialize)]
struct ApproveForm {
    user_code: String,
}

/// `POST /auth/device/approve` — mint an API key for the logged-in user and
/// attach it to the grant.
async fn approve_submit(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Form(form): Form<ApproveForm>,
) -> Html<String> {
    let token =
        match ApiKey::mint(&state.database, user.id(), "pack-cli (device login)", None).await {
            Ok((_, token)) => token,
            Err(e) => return result_page("Error", &format!("could not mint API key: {e}")),
        };

    if state.device.approve(&form.user_code, token) {
        result_page(
            "Approved ✓",
            "Device authorized. Return to your terminal — the CLI will finish logging in.",
        )
    } else {
        result_page(
            "Not found",
            "That code is unknown or expired. Re-run `pack login` for a fresh code.",
        )
    }
}

#[derive(Deserialize)]
struct TokenReq {
    device_code: String,
}

/// `POST /auth/device/token` — CLI polls here. Unauthenticated.
async fn poll_token(State(state): State<AppState>, Json(req): Json<TokenReq>) -> Json<Value> {
    match state.device.poll(&req.device_code) {
        PollResult::Pending => Json(json!({ "status": "authorization_pending" })),
        PollResult::Approved(token) => Json(json!({ "status": "approved", "api_key": token })),
        PollResult::Expired => Json(json!({ "status": "expired" })),
    }
}
