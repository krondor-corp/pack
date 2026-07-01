//! OAuth 2.0 device-authorization flow (RFC 8628) for the `pack` CLI.
//!
//! 1. CLI `POST /auth/device/code` → `{device_code, user_code, verification_uri…}`.
//! 2. User opens `verification_uri_complete` in a browser (reusing their Google
//!    session) and approves → server mints an API key and attaches it.
//! 3. CLI polls `POST /auth/device/token` with the device_code → gets the key.

mod store;

pub use store::DeviceStore;

use axum::extract::{Form, Query, State};
use axum::response::Html;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use super::RequireUser;
use crate::database::models::ApiKey;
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

/// `GET /auth/device?code=…` — the browser approval page. Requires a logged-in
/// session (redirects to Google login if missing).
async fn approve_page(RequireUser(_user): RequireUser, Query(q): Query<CodeQuery>) -> Html<String> {
    Html(approve_html(&q.code.unwrap_or_default()))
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
            Err(e) => {
                return Html(message_html(
                    "Error",
                    &format!("could not mint API key: {e}"),
                ))
            }
        };

    if state.device.approve(&form.user_code, token) {
        Html(message_html(
            "Approved ✓",
            "Device authorized. Return to your terminal — the CLI will finish logging in.",
        ))
    } else {
        Html(message_html(
            "Not found",
            "That code is unknown or expired. Re-run `pack login` for a fresh code.",
        ))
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

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

const STYLE: &str = "body{font-family:system-ui,sans-serif;max-width:32rem;margin:4rem auto;padding:0 1rem;color:#18181b}\
.code{font:1.5rem ui-monospace,monospace;letter-spacing:.15em;background:#f4f4f5;padding:.5rem 1rem;border-radius:.5rem;display:inline-block}\
button{font-size:1rem;padding:.6rem 1.4rem;border:0;border-radius:.5rem;background:#18181b;color:#fff;cursor:pointer}\
.muted{color:#71717a}";

fn approve_html(code: &str) -> String {
    let code = html_escape(code);
    format!(
        "<!doctype html><html><head><meta charset=utf-8><title>Authorize pack CLI</title>\
<style>{STYLE}</style></head><body>\
<h1>Authorize the pack CLI</h1>\
<p>A command-line client is requesting access to your Pack account. Confirm the code shown in your terminal:</p>\
<p class=code>{code}</p>\
<form method=post action=\"/auth/device/approve\">\
<input type=hidden name=user_code value=\"{code}\">\
<button type=submit>Approve</button>\
</form>\
<p class=muted>Only approve if you started this from your own terminal.</p>\
</body></html>"
    )
}

fn message_html(title: &str, body: &str) -> String {
    let (title, body) = (html_escape(title), html_escape(body));
    format!(
        "<!doctype html><html><head><meta charset=utf-8><title>{title}</title>\
<style>{STYLE}</style></head><body><h1>{title}</h1><p>{body}</p></body></html>"
    )
}
