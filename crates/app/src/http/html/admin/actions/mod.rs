pub mod approve;
pub mod demote;
pub mod promote;
pub mod unapprove;

use axum::http::HeaderMap;
use axum::response::{Html, IntoResponse, Redirect};

use crate::database::models::{User, UserListItem};

use super::views::dashboard::render_user_row;

/// HTMX request → swap just the row. Plain request → redirect to the full page.
/// `updated` is None when the target user is gone (race) — we fall back to a
/// redirect so the user sees the refreshed list.
pub(super) fn row_or_redirect(
    updated: Option<User>,
    admin_id: &str,
    headers: &HeaderMap,
) -> axum::response::Response {
    if headers.contains_key("HX-Request") {
        if let Some(u) = updated {
            return Html(render_user_row(&UserListItem::from(u), admin_id)).into_response();
        }
    }
    Redirect::to("/_admin/").into_response()
}
