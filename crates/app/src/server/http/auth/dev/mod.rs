//! `/auth/dev/login` — the dev-trust login. GET shows an email form, POST
//! signs in as whatever email was typed, as an approved admin. No password,
//! no OAuth client: it trusts whoever is at the keyboard.
//!
//! Compiled only with the `dev-login` feature, mounted only when `PACK_AUTH`
//! lists `dev-trust`, and the config refuses that unless `HOST_NAME` is
//! loopback or a `.local` name.

mod form;
mod submit;

use axum::routing::get;
use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/login", get(form::handler).post(submit::handler))
}
